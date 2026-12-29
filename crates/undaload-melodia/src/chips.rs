//! Los chips de sonido que se imitan aquí con unas pocas líneas: los de tabla de onda y los que tocan grabaciones.

use crate::adpcm;

/// La cuarta parte de una muestra: los de tabla de onda se miran cuatro veces por cada una, y así no chirrían.
const FINO: u32 = 4;

/// Algo que va a su propio ritmo, llevado a 44 100: si va mucho más deprisa, la media; si no, entre una muestra y la
/// siguiente.
pub struct Paso {
    ritmo: f64,
    fase: f64,
    antes: [f32; 2],
    ahora: [f32; 2],
}

impl Paso {
    pub fn nuevo(ritmo: f64) -> Self {
        Self {
            ritmo: ritmo / 44_100.0,
            fase: 0.0,
            antes: [0.0; 2],
            ahora: [0.0; 2],
        }
    }

    pub fn sacar(&mut self, sigue: &mut dyn FnMut() -> [f32; 2]) -> [f32; 2] {
        self.fase += self.ritmo;
        let n = self.fase as u32;
        self.fase -= f64::from(n);
        if self.ritmo >= 3.0 {
            let mut suma = [0.0; 2];
            for _ in 0..n {
                let v = sigue();
                suma = [suma[0] + v[0], suma[1] + v[1]];
            }
            return suma.map(|v| v / n.max(1) as f32);
        }
        for _ in 0..n {
            self.antes = self.ahora;
            self.ahora = sigue();
        }
        let f = self.fase as f32;
        [0, 1].map(|l| self.antes[l] + (self.ahora[l] - self.antes[l]) * f)
    }

    /// Da los pasos de una muestra a quien ya hace él la media.
    pub fn contar(&mut self, paso: &mut dyn FnMut()) {
        self.fase += self.ritmo;
        while self.fase >= 1.0 {
            self.fase -= 1.0;
            paso();
        }
    }
}

/// Una onda corta que se repite.
#[derive(Clone, Copy, Default)]
struct Vuelta {
    /// En trozos de onda, con 16 bits de decimales.
    fase: u32,
    paso: u32,
}

impl Vuelta {
    fn poner(&mut self, por_segundo: f64, ritmo: u32) {
        self.paso = (por_segundo / f64::from(ritmo * FINO) * 65_536.0).min(4e9) as u32;
    }

    fn sigue(&mut self) -> usize {
        self.fase = self.fase.wrapping_add(self.paso);
        (self.fase >> 16) as usize
    }
}

/// El K051649 de Konami, el SCC de los cartuchos de MSX: cinco voces con la onda que se quiera.
pub struct Scc {
    ondas: [[i8; 32]; 5],
    periodo: [u16; 5],
    volumen: [u8; 5],
    puestas: u8,
    vuelta: [Vuelta; 5],
    reloj: u32,
    ritmo: u32,
}

impl Scc {
    pub fn nuevo(reloj: u32, ritmo: u32) -> Self {
        Self {
            ondas: [[0; 32]; 5],
            periodo: [0; 5],
            volumen: [0; 5],
            puestas: 0,
            vuelta: Default::default(),
            reloj,
            ritmo,
        }
    }

    /// `zona`: 0 las ondas, 1 los tonos, 2 el volumen, 3 las voces puestas y 4 las ondas con la quinta aparte.
    pub fn escribir(&mut self, zona: u8, r: u8, v: u8) {
        let i = usize::from(r);
        match zona {
            0 | 4 if i < 0xA0 => {
                self.ondas[i / 32][i % 32] = v as i8;
                if zona == 0 && i >= 0x60 {
                    self.ondas[4][i % 32] = v as i8;
                }
            }
            1 if i < 10 => {
                let n = i / 2;
                let mut p = self.periodo[n].to_le_bytes();
                p[i & 1] = v;
                self.periodo[n] = u16::from_le_bytes(p) & 0xFFF;
                let p = f64::from(self.periodo[n]) + 1.0;
                // Con un periodo tan corto, el chip se para.
                let suena = if p <= 9.0 {
                    0.0
                } else {
                    f64::from(self.reloj) / p
                };
                self.vuelta[n].poner(suena, self.ritmo);
            }
            2 if i < 5 => self.volumen[i] = v & 15,
            3 => self.puestas = v,
            _ => {}
        }
    }

    /// Lo mismo desde las direcciones en que lo ve un MSX. `mas` es el modelo de después, con la quinta onda aparte.
    pub fn escribir_msx(&mut self, a: u8, v: u8, mas: bool) {
        let base = if mas { 0xA0 } else { 0x80 };
        match a {
            _ if a < base => self.escribir(if mas { 4 } else { 0 }, a, v),
            _ if a < base + 10 => self.escribir(1, a - base, v),
            _ if a < base + 15 => self.escribir(2, a - base - 10, v),
            _ if a == base + 15 => self.escribir(3, 0, v),
            _ => {}
        }
    }

    pub fn paso(&mut self) -> f32 {
        let mut suma = 0;
        for n in 0..5 {
            for _ in 0..FINO {
                let i = self.vuelta[n].sigue() & 31;
                if self.puestas >> n & 1 != 0 {
                    suma += i32::from(self.ondas[n][i]) * i32::from(self.volumen[n]);
                }
            }
        }
        suma as f32 / (128 * 15 * 5 * FINO) as f32
    }
}

#[derive(Clone, Copy, Default)]
struct VozHuc {
    onda: [u8; 32],
    escribe: usize,
    periodo: u16,
    control: u8,
    reparto: u8,
    directo: u8,
    ruido: u8,
    vuelta: Vuelta,
    azar: Vuelta,
    lfsr: u32,
}

/// El HuC6280 de la PC Engine: seis voces de 32 puntos.
pub struct Huc {
    voces: [VozHuc; 6],
    cual: usize,
    reparto: u8,
    reloj: u32,
    ritmo: u32,
}

impl Huc {
    pub fn nuevo(reloj: u32, ritmo: u32) -> Self {
        let voz = VozHuc {
            lfsr: 1,
            ..VozHuc::default()
        };
        Self {
            voces: [voz; 6],
            cual: 0,
            reparto: 0xFF,
            reloj,
            ritmo,
        }
    }

    pub fn escribir(&mut self, r: u8, v: u8) {
        match r {
            0 => self.cual = usize::from(v & 7),
            1 => self.reparto = v,
            _ => {}
        }
        let (reloj, ritmo) = (f64::from(self.reloj), self.ritmo);
        let Some(c) = self.voces.get_mut(self.cual) else {
            return;
        };
        match r {
            2 => c.periodo = c.periodo & 0xF00 | u16::from(v),
            3 => c.periodo = c.periodo & 0xFF | u16::from(v & 15) << 8,
            4 => {
                if c.control & 0x40 != 0 && v & 0x40 == 0 {
                    c.escribe = 0;
                }
                c.control = v;
            }
            5 => c.reparto = v,
            6 if c.control & 0x40 != 0 => c.directo = v & 31,
            6 => {
                c.onda[c.escribe] = v & 31;
                c.escribe = (c.escribe + 1) & 31;
            }
            7 => {
                c.ruido = v;
                c.azar
                    .poner(reloj / 64.0 / f64::from((v & 31 ^ 31).max(1)), ritmo);
            }
            _ => {}
        }
        if matches!(r, 2 | 3) {
            let p = if c.periodo == 0 { 4096 } else { c.periodo };
            c.vuelta.poner(reloj / f64::from(p), ritmo);
        }
    }

    pub fn paso(&mut self) -> [f32; 2] {
        let mut sale = [0.0; 2];
        for (n, c) in self.voces.iter_mut().enumerate() {
            if c.control & 0x80 == 0 {
                continue;
            }
            let mut suma = 0;
            for _ in 0..FINO {
                let v = if c.control & 0x40 != 0 {
                    c.directo
                } else if n >= 4 && c.ruido & 0x80 != 0 {
                    let antes = c.azar.fase >> 16;
                    if c.azar.sigue() as u32 != antes {
                        let l = c.lfsr;
                        let bit = (l ^ l >> 1 ^ l >> 11 ^ l >> 12 ^ l >> 17) & 1;
                        c.lfsr = l >> 1 | bit << 17;
                    }
                    if c.lfsr & 1 != 0 { 31 } else { 0 }
                } else {
                    c.onda[c.vuelta.sigue() & 31]
                };
                suma += i32::from(v) * 2 - 31;
            }
            let v = suma as f32 / (31 * FINO * 6) as f32;
            for (lado, s) in sale.iter_mut().enumerate() {
                let de = |r: u8| u32::from(if lado == 0 { r >> 4 } else { r & 15 });
                // Todo baja en pasos de decibelio y medio.
                let menos = u32::from(31 - (c.control & 31))
                    + 2 * (15 - de(c.reparto))
                    + 2 * (15 - de(self.reparto));
                if menos < 60 {
                    *s += v * 10_f32.powf(menos as f32 * -0.075);
                }
            }
        }
        sale
    }
}

/// El MSM6295 de Oki: cuatro voces grabadas, de muchas recreativas.
pub struct Oki {
    voces: [Hablada; 4],
    espera: Option<u8>,
    banco: usize,
}

#[derive(Clone, Copy, Default)]
struct Hablada {
    suena: bool,
    /// En medios bytes.
    donde: usize,
    fin: usize,
    menos: usize,
    valor: i32,
    paso: i32,
}

impl Oki {
    pub fn nuevo() -> Self {
        Self {
            voces: Default::default(),
            espera: None,
            banco: 0,
        }
    }

    pub fn escribir(&mut self, r: u8, v: u8, rom: &[u8]) {
        match r {
            0 => {}
            0x0F => {
                self.banco = usize::from(v) << 18;
                return;
            }
            _ => return,
        }
        let Some(frase) = self.espera.take() else {
            if v & 0x80 != 0 {
                self.espera = Some(v & 0x7F);
            } else {
                for (n, voz) in self.voces.iter_mut().enumerate() {
                    voz.suena &= v >> (3 + n) & 1 == 0;
                }
            }
            return;
        };
        let i = self.banco + usize::from(frase) * 8;
        let Some(t) = rom.get(i..i + 6) else { return };
        let de =
            |t: &[u8]| usize::from(t[0] & 3) << 16 | usize::from(t[1]) << 8 | usize::from(t[2]);
        let (empieza, fin) = (de(&t[..3]), de(&t[3..]));
        if fin <= empieza {
            return;
        }
        for (n, voz) in self.voces.iter_mut().enumerate() {
            if v >> (4 + n) & 1 != 0 && !voz.suena {
                *voz = Hablada {
                    suena: true,
                    donde: (self.banco + empieza) * 2,
                    fin: (self.banco + fin) * 2 + 1,
                    menos: usize::from(v & 15),
                    valor: -2,
                    paso: 0,
                };
            }
        }
    }

    pub fn paso(&mut self, rom: &[u8]) -> f32 {
        const VOLUMEN: [i32; 16] = [32, 22, 16, 11, 8, 6, 4, 3, 2, 0, 0, 0, 0, 0, 0, 0];
        let mut suma = 0;
        for v in &mut self.voces {
            if !v.suena {
                continue;
            }
            let byte = rom.get(v.donde / 2).copied().unwrap_or(0);
            let dato = if v.donde & 1 == 0 {
                byte >> 4
            } else {
                byte & 15
            };
            let delta = (2 * i32::from(dato & 7) + 1) * adpcm::PASOS[v.paso as usize] / 8;
            v.valor = (v.valor + if dato & 8 != 0 { -delta } else { delta }).clamp(-2048, 2047);
            v.paso = (v.paso + adpcm::SIGUE[usize::from(dato & 7)]).clamp(0, 48);
            suma += v.valor * VOLUMEN[v.menos];
            v.donde += 1;
            v.suena = v.donde <= v.fin;
        }
        suma as f32 / (2048 * 32 * 4) as f32
    }
}

/// El de las recreativas de Sega: dieciséis voces grabadas.
pub struct SegaPcm {
    r: Box<[u8; 256]>,
    bajo: [u8; 16],
    mueve: u32,
    mascara: u8,
}

impl SegaPcm {
    pub fn nuevo(como: u32) -> Self {
        Self {
            r: Box::new([0xFF; 256]),
            bajo: [0; 16],
            mueve: como & 0xFF,
            mascara: 0x70 | (como >> 16) as u8 & 0xFC,
        }
    }

    pub fn escribir(&mut self, r: u16, v: u8) {
        self.r[usize::from(r & 0xFF)] = v;
    }

    pub fn paso(&mut self, rom: &[u8]) -> [f32; 2] {
        let mut sale = [0; 2];
        for n in 0..16 {
            let i = n * 8;
            let r = &mut self.r;
            if r[0x86 + i] & 1 != 0 {
                continue;
            }
            let banco = u32::from(r[0x86 + i] & self.mascara) << self.mueve.min(16);
            let mut donde = u32::from(r[0x85 + i]) << 16
                | u32::from(r[0x84 + i]) << 8
                | u32::from(self.bajo[n]);
            let vuelve = u32::from(r[5 + i]) << 16 | u32::from(r[4 + i]) << 8;
            if donde >> 16 == u32::from(r[6 + i].wrapping_add(1)) {
                if r[0x86 + i] & 2 != 0 {
                    r[0x86 + i] |= 1;
                    continue;
                }
                donde = vuelve;
            }
            let v = rom
                .get((banco + (donde >> 8)) as usize)
                .copied()
                .unwrap_or(0x80);
            let v = i32::from(v) - 0x80;
            sale[0] += v * i32::from(r[2 + i] & 0x7F);
            sale[1] += v * i32::from(r[3 + i] & 0x7F);
            donde = (donde + u32::from(r[7 + i])) & 0xFF_FFFF;
            r[0x84 + i] = (donde >> 8) as u8;
            r[0x85 + i] = (donde >> 16) as u8;
            self.bajo[n] = donde as u8;
        }
        sale.map(|v| v as f32 / (128 * 127 * 8) as f32)
    }
}

#[derive(Clone, Copy, Default)]
struct VozRf {
    volumen: u8,
    reparto: u8,
    paso: u16,
    vuelve: u16,
    empieza: u8,
    /// Con once bits de decimales.
    donde: u32,
}

/// El RF5C164 del Mega-CD y su hermano de las recreativas: ocho voces y su propia memoria.
pub struct Ricoh {
    voces: [VozRf; 8],
    pub ram: Vec<u8>,
    cual: usize,
    banco: usize,
    encendido: bool,
    calladas: u8,
}

impl Ricoh {
    pub fn nuevo() -> Self {
        Self {
            voces: Default::default(),
            ram: vec![0; 0x1_0000],
            cual: 0,
            banco: 0,
            encendido: false,
            calladas: 0xFF,
        }
    }

    /// Escribe en su memoria, en el banco que tenga puesto.
    pub fn guardar(&mut self, donde: usize, v: u8) {
        self.ram[(self.banco | donde) & 0xFFFF] = v;
    }

    pub fn escribir(&mut self, r: u8, v: u8) {
        let c = &mut self.voces[self.cual];
        match r {
            0 => c.volumen = v,
            1 => c.reparto = v,
            2 => c.paso = c.paso & 0xFF00 | u16::from(v),
            3 => c.paso = c.paso & 0xFF | u16::from(v) << 8,
            4 => c.vuelve = c.vuelve & 0xFF00 | u16::from(v),
            5 => c.vuelve = c.vuelve & 0xFF | u16::from(v) << 8,
            6 => {
                c.empieza = v;
                if self.calladas >> self.cual & 1 != 0 {
                    c.donde = u32::from(v) << 19;
                }
            }
            7 => {
                self.encendido = v & 0x80 != 0;
                if v & 0x40 != 0 {
                    self.cual = usize::from(v & 7);
                } else {
                    self.banco = usize::from(v & 15) << 12;
                }
            }
            8 => {
                self.calladas = v;
                for (n, c) in self.voces.iter_mut().enumerate() {
                    if v >> n & 1 != 0 {
                        c.donde = u32::from(c.empieza) << 19;
                    }
                }
            }
            _ => {}
        }
    }

    pub fn paso(&mut self) -> [f32; 2] {
        let mut sale = [0; 2];
        if !self.encendido {
            return [0.0; 2];
        }
        for (n, c) in self.voces.iter_mut().enumerate() {
            if self.calladas >> n & 1 != 0 {
                continue;
            }
            let mut v = self.ram[(c.donde >> 11 & 0xFFFF) as usize];
            if v == 0xFF {
                c.donde = u32::from(c.vuelve) << 11;
                v = self.ram[usize::from(c.vuelve)];
                if v == 0xFF {
                    continue;
                }
            }
            c.donde = c.donde.wrapping_add(u32::from(c.paso)) & 0x7FF_FFFF;
            let signo = if v & 0x80 != 0 { 1 } else { -1 };
            for (lado, s) in sale.iter_mut().enumerate() {
                let g = i32::from(c.reparto >> (4 * lado) & 15) * i32::from(c.volumen);
                *s += signo * ((i32::from(v & 0x7F) * g) >> 5);
            }
        }
        sale.map(|v| v as f32 / 32_768.0)
    }
}

/// Dos canales de sonido por pulsos, los de la 32X.
#[derive(Default)]
pub struct Pwm {
    ciclo: u16,
    sale: [u16; 2],
}

impl Pwm {
    pub fn escribir(&mut self, r: u8, v: u16) {
        match r {
            1 => self.ciclo = v,
            2 => self.sale[0] = v,
            3 => self.sale[1] = v,
            4 => self.sale = [v; 2],
            _ => {}
        }
    }

    pub fn paso(&self) -> [f32; 2] {
        let medio = f32::from(self.ciclo) / 2.0;
        if medio < 1.0 {
            return [0.0; 2];
        }
        self.sale.map(|v| {
            if v == 0 {
                0.0
            } else {
                (f32::from(v) - medio) / medio
            }
        })
    }
}
