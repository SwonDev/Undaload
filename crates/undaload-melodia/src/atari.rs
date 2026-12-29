//! Música de los Atari de ocho bits: un programa para su procesador y su chip, el POKEY.

use mos6510::{Bus, Cpu, Model};

use crate::bytes::{le16, limpio};
use crate::{Cartel, Falla, Maquina, Pista, Res};

const RITMO: u32 = 44_100;
const RELOJ: u32 = 1_773_447;
/// Ciclos de cada línea de la pantalla.
const LINEA: u32 = 114;
/// Aquí espera el procesador, en el sitio de un chip que no hace falta.
const VUELTA: u16 = 0xD5F0;

struct Ficha {
    tipo: u8,
    empieza: u16,
    toca: u16,
    musica: u16,
    /// Líneas entre una llamada y la siguiente.
    cada: u32,
    dos: bool,
    canciones: usize,
    primera: usize,
    tiempos: Vec<(f64, bool)>,
    nombre: String,
    autor: String,
    fecha: String,
    /// Dónde empieza el programa.
    datos: usize,
}

fn leer(b: &[u8]) -> Res<Ficha> {
    let datos = b
        .windows(2)
        .take(8192)
        .position(|v| v == [0xFF, 0xFF])
        .ok_or(Falla::Danado)?;
    let mut f = Ficha {
        tipo: 0,
        empieza: 0,
        toca: 0,
        musica: 0,
        cada: 312,
        dos: false,
        canciones: 1,
        primera: 0,
        tiempos: Vec::new(),
        nombre: String::new(),
        autor: String::new(),
        fecha: String::new(),
        datos,
    };
    for l in b[..datos].split(|c| *c == b'\n') {
        let l = String::from_utf8_lossy(l);
        let (clave, valor) = l.trim().split_once(' ').unwrap_or((l.trim(), ""));
        let texto = || {
            Some(limpio(valor.trim_matches('"')))
                .filter(|t| t != "<?>")
                .unwrap_or_default()
        };
        let hexa = || u16::from_str_radix(valor.trim(), 16).map_err(|_| Falla::Danado);
        match clave {
            "AUTHOR" => f.autor = texto(),
            "NAME" => f.nombre = texto(),
            "DATE" => f.fecha = texto(),
            "TYPE" => f.tipo = valor.bytes().next().unwrap_or(0),
            "SONGS" => f.canciones = valor.parse::<usize>().unwrap_or(1).clamp(1, 255),
            "DEFSONG" => f.primera = valor.parse().unwrap_or(0),
            "FASTPLAY" => f.cada = valor.parse::<u32>().unwrap_or(312).clamp(1, 312),
            "STEREO" => f.dos = true,
            "INIT" => f.empieza = hexa()?,
            "PLAYER" => f.toca = hexa()?,
            "MUSIC" => f.musica = hexa()?,
            "TIME" => {
                let (tiempo, vuelve) = valor.split_once(' ').unwrap_or((valor, ""));
                let s = tiempo
                    .split(':')
                    .try_fold(0.0, |s, t| Some(s * 60.0 + t.parse::<f64>().ok()?));
                f.tiempos.push((s.unwrap_or(0.0), vuelve.contains("LOOP")));
            }
            _ => {}
        }
    }
    // Los otros dos tipos son para programas que se encargan ellos de todo.
    if !matches!(f.tipo, b'B'..=b'D') {
        return Err(Falla::SinChip);
    }
    Ok(f)
}

pub fn cartel(b: &[u8]) -> Res<Cartel> {
    let f = leer(b)?;
    let pistas = (0..f.canciones).map(|i| {
        let (dura, vuelve) = f.tiempos.get(i).copied().unwrap_or((0.0, false));
        Pista {
            segundos: Some(dura).filter(|d| *d > 0.0),
            fundido: vuelve.then_some(4.0),
            ..Pista::default()
        }
    });
    Ok(Cartel {
        formato: "Música de Atari de 8 bits".to_owned(),
        pistas: pistas.collect(),
        album: f.nombre,
        autor: f.autor,
        derechos: f.fecha,
        primera: f.primera,
        ..Cartel::default()
    })
}

#[derive(Clone, Copy, Default)]
struct Voz {
    periodo: u8,
    control: u8,
    cuenta: u32,
    alto: bool,
}

/// El chip de sonido.
struct Pokey {
    voces: [Voz; 4],
    control: u8,
    /// Los generadores de azar, de 4, 5, 9 y 17 bits.
    azar: [u32; 4],
    lentos: [u32; 2],
    /// Lo que guardan las voces filtradas.
    filtro: [bool; 2],
    puesto: bool,
}

impl Pokey {
    fn nuevo() -> Self {
        Self {
            voces: Default::default(),
            control: 0,
            azar: [15, 31, 511, 0x1_FFFF],
            lentos: [0; 2],
            filtro: [false; 2],
            puesto: true,
        }
    }

    fn leer(&self, r: u8) -> u8 {
        match r {
            0x0A => {
                let i = if self.control & 0x80 != 0 { 2 } else { 3 };
                !(self.azar[i] as u8)
            }
            _ => 0xFF,
        }
    }

    fn escribir(&mut self, r: u8, v: u8) {
        match r {
            0..8 => {
                let voz = &mut self.voces[usize::from(r / 2)];
                if r & 1 == 0 {
                    voz.periodo = v;
                } else {
                    voz.control = v;
                }
            }
            8 => self.control = v,
            9 => {
                for n in 0..4 {
                    self.voces[n].cuenta = self.periodo(n);
                }
            }
            15 => self.puesto = v & 3 != 0,
            _ => {}
        }
    }

    /// Lo que cuenta una voz de una vuelta a otra, en golpes de su reloj.
    fn periodo(&self, n: usize) -> u32 {
        let suyo = u32::from(self.voces[n].periodo);
        let c = self.control;
        let (junta, rapida) = if n < 2 {
            (c & 0x10, c & 0x40)
        } else {
            (c & 8, c & 0x20)
        };
        if junta != 0 && n & 1 == 1 {
            let entero = suyo << 8 | u32::from(self.voces[n - 1].periodo);
            return if rapida != 0 { entero + 7 } else { entero + 1 };
        }
        if rapida != 0 && n & 1 == 0 {
            suyo + 4
        } else {
            suyo + 1
        }
    }

    /// Un ciclo del procesador. Dice lo que suena, de 0 a 60.
    fn paso(&mut self) -> u32 {
        if self.puesto {
            let bit = |v: u32, a: u32, b: u32| (v >> a ^ v >> b) & 1;
            let a = &mut self.azar;
            a[0] = a[0] >> 1 | bit(a[0], 0, 1) << 3;
            a[1] = a[1] >> 1 | bit(a[1], 0, 2) << 4;
            a[2] = a[2] >> 1 | bit(a[2], 0, 5) << 8;
            a[3] = a[3] >> 1 | bit(a[3], 0, 5) << 16;
        }
        let mut late = [false; 2];
        for (cuenta, (cada, late)) in self
            .lentos
            .iter_mut()
            .zip([28, 114].into_iter().zip(&mut late))
        {
            *cuenta += 1;
            if *cuenta >= cada {
                (*cuenta, *late) = (0, true);
            }
        }
        let base = late[usize::from(self.control & 1 != 0)];
        let mut suma = 0;
        for n in 0..4 {
            let c = self.control;
            let rapida = n == 0 && c & 0x40 != 0 || n == 2 && c & 0x20 != 0;
            // Las que van juntas llevan el reloj de la primera.
            let junta_rapida = n == 1 && c & 0x50 == 0x50 || n == 3 && c & 0x28 == 0x28;
            if base || rapida || junta_rapida {
                self.voces[n].cuenta = self.voces[n].cuenta.saturating_sub(1);
                if self.voces[n].cuenta == 0 {
                    self.voces[n].cuenta = self.periodo(n);
                    self.vuelta(n);
                }
            }
            let v = &self.voces[n];
            let filtrada = n < 2 && c & if n == 0 { 4 } else { 2 } != 0;
            let alto = v.alto ^ (filtrada && self.filtro[n]);
            // Con ese bit, el volumen manda solo: así se tocan grabaciones.
            if v.control & 0x10 != 0 || alto {
                suma += u32::from(v.control & 15);
            }
        }
        suma
    }

    /// La cuenta de una voz ha dado la vuelta.
    fn vuelta(&mut self, n: usize) {
        if n >= 2 {
            self.filtro[n - 2] = self.voces[n - 2].alto;
        }
        let c = self.voces[n].control;
        if c & 0x80 == 0 && self.azar[1] & 1 == 0 {
            return;
        }
        let azar = if self.control & 0x80 != 0 {
            self.azar[2]
        } else {
            self.azar[3]
        };
        let v = &mut self.voces[n];
        v.alto = if c & 0x20 != 0 {
            !v.alto
        } else if c & 0x40 != 0 {
            self.azar[0] & 1 != 0
        } else {
            azar & 1 != 0
        };
    }
}

struct Placa {
    ram: Box<[u8; 0x1_0000]>,
    pokeys: [Pokey; 2],
    dos: bool,
    linea: u32,
}

impl Bus for Placa {
    fn read(&mut self, a: u16) -> u8 {
        match a {
            VUELTA => 0x4C,
            0xD5F1 => VUELTA as u8,
            0xD5F2 => (VUELTA >> 8) as u8,
            0xD200..0xD300 => {
                let cual = usize::from(self.dos && a & 0x10 != 0);
                self.pokeys[cual].leer(a as u8 & 15)
            }
            // La línea que se pinta, y si la consola es europea.
            0xD40B => (self.linea / 2) as u8,
            0xD014 => 1,
            _ => self.ram[usize::from(a)],
        }
    }

    fn write(&mut self, a: u16, v: u8) {
        match a {
            0xD200..0xD300 => {
                let cual = usize::from(self.dos && a & 0x10 != 0);
                self.pokeys[cual].escribir(a as u8 & 15, v);
            }
            0xD000..0xD800 => {}
            _ => self.ram[usize::from(a)] = v,
        }
    }
}

struct Atari {
    cpu: Cpu,
    placa: Placa,
    f: Ficha,
    ciclo: u32,
    lineas: u32,
    fase: u32,
    /// Lo que falta por hacer antes de empezar: el que prepara la música y el que elige la canción.
    antes: Vec<(u16, [u8; 3])>,
    pendiente: bool,
    /// El programa que siempre está en marcha, donde se le ha interrumpido.
    debajo: Option<(u16, [u8; 5])>,
    continua: [f32; 2],
}

pub fn maquina(b: &[u8], cual: usize) -> Res<Box<dyn Maquina>> {
    let f = leer(b)?;
    let mut ram = Box::new([0; 0x1_0000]);
    let mut va = f.datos;
    // Trozos de memoria, cada uno con dónde empieza y dónde acaba.
    while let (Ok(desde), Ok(hasta)) = (le16(b, va), le16(b, va + 2)) {
        if desde == 0xFFFF {
            va += 2;
            continue;
        }
        va += 4;
        let mide = usize::from(hasta).saturating_sub(usize::from(desde)) + 1;
        let suyos = &b[va.min(b.len())..(va + mide).min(b.len())];
        ram[usize::from(desde)..][..suyos.len()].copy_from_slice(suyos);
        va += mide;
    }
    let n = cual as u8;
    let [bajo, alto] = f.musica.to_le_bytes();
    let antes = match f.tipo {
        b'C' => vec![
            (f.toca.wrapping_add(3), [0, n, 0]),
            (f.toca.wrapping_add(3), [0x70, bajo, alto]),
        ],
        _ => vec![(f.empieza, [n, 0, 0])],
    };
    let mut a = Atari {
        cpu: Cpu::new(Model::Mos6502),
        placa: Placa {
            ram,
            pokeys: [Pokey::nuevo(), Pokey::nuevo()],
            dos: f.dos,
            linea: 0,
        },
        f,
        ciclo: 0,
        lineas: 0,
        fase: 0,
        antes,
        pendiente: false,
        debajo: None,
        continua: [0.0; 2],
    };
    a.cpu.jump(VUELTA);
    a.cpu.s = 0xFF;
    Ok(Box::new(a))
}

impl Atari {
    fn llamar(&mut self, a: u16, r: [u8; 3]) {
        let [bajo, alto] = VUELTA.wrapping_sub(1).to_le_bytes();
        for v in [alto, bajo] {
            self.placa.ram[0x100 | usize::from(self.cpu.s)] = v;
            self.cpu.s = self.cpu.s.wrapping_sub(1);
        }
        [self.cpu.a, self.cpu.x, self.cpu.y] = r;
        self.cpu.p = 0x24;
        self.cpu.jump(a);
    }

    fn un_ciclo(&mut self) -> [u32; 2] {
        self.cpu.tick(&mut self.placa);
        self.ciclo += 1;
        if self.ciclo == LINEA {
            self.ciclo = 0;
            self.placa.linea = (self.placa.linea + 1) % 312;
            self.lineas += 1;
            if self.lineas >= self.f.cada {
                self.lineas = 0;
                self.pendiente = true;
            }
        }
        if self.cpu.at_instruction_boundary() || self.cpu.jammed() {
            self.repartir();
        }
        let uno = self.placa.pokeys[0].paso();
        let otro = if self.placa.dos {
            self.placa.pokeys[1].paso()
        } else {
            uno
        };
        [uno, otro]
    }

    /// Entre una instrucción y otra: lo que toque llamar.
    fn repartir(&mut self) {
        let espera = (VUELTA..VUELTA + 3).contains(&self.cpu.pc) || self.cpu.jammed();
        if espera && let Some((a, r)) = self.antes.pop() {
            self.llamar(a, r);
            return;
        }
        // Los de este tipo no vuelven nunca: se les interrumpe y luego siguen.
        if espera && let Some((pc, [a, x, y, s, p])) = self.debajo.take() {
            self.cpu.jump(pc);
            (self.cpu.a, self.cpu.x, self.cpu.y, self.cpu.s, self.cpu.p) = (a, x, y, s, p);
            return;
        }
        if !self.pendiente || self.f.toca == 0 || !self.antes.is_empty() {
            return;
        }
        let toca = if self.f.tipo == b'C' {
            self.f.toca.wrapping_add(6)
        } else {
            self.f.toca
        };
        if espera {
            self.pendiente = false;
            self.cpu.s = 0xFF;
            self.llamar(toca, [0; 3]);
        } else if self.f.tipo == b'D' && self.debajo.is_none() {
            self.pendiente = false;
            let c = &self.cpu;
            self.debajo = Some((c.pc, [c.a, c.x, c.y, c.s, c.p]));
            self.llamar(toca, [0; 3]);
        }
    }
}

impl Maquina for Atari {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        for s in sale {
            let (mut suma, mut n) = ([0; 2], 0);
            while self.fase < RELOJ {
                self.fase += RITMO;
                let v = self.un_ciclo();
                suma = [suma[0] + v[0], suma[1] + v[1]];
                n += 1;
            }
            self.fase -= RELOJ;
            for lado in 0..2 {
                let v = suma[lado] as f32 / (n as f32 * 60.0);
                self.continua[lado] += (v - self.continua[lado]) * 0.0007;
                s[lado] = ((v - self.continua[lado]) * 30_000.0) as i16;
            }
        }
    }
}
