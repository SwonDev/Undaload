//! Dos chips de síntesis FM de Yamaha: el YM2151, de las recreativas y el X68000, y el YM2413, del MSX y la Master
//! System japonesa. Adaptado de `ymfm`, de Aaron Giles, que es BSD de tres cláusulas: su licencia está en
//! `licencias/ymfm.txt`.

use std::sync::LazyLock;

/// Un operador callado del todo.
const CALLADO: u16 = 0x3FF;
const SIN_OIRSE: u16 = 0x380;
/// De aquí en adelante, el ataque es inmediato.
const DE_GOLPE: u8 = 62;

/// Seno en logaritmo, un cuarto de vuelta.
static SENO: LazyLock<[u16; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let x = ((i as f64 + 0.5) * std::f64::consts::PI / 512.0).sin();
        (-x.log2() * 256.0).round() as u16
    })
});
/// De logaritmo a amplitud.
static POTENCIA: LazyLock<[u16; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let x = 2_f64.powf(1.0 - (i as f64 + 1.0) / 256.0);
        (((x - 1.0) * 1024.0).round() as u16 | 0x400) << 2
    })
});
/// Lo que avanza la fase en cada una de las 768 alturas de una octava.
static ALTURAS: LazyLock<[u32; 768]> = LazyLock::new(|| {
    std::array::from_fn(|i| (1299.0 * 2_f64.powf(i as f64 / 768.0)).round() as u32 * 32)
});

const SUBE: [u32; 16] = [
    0x1111_1111,
    0x2111_2111,
    0x2121_2121,
    0x2221_2221,
    0x2222_2222,
    0x4222_4222,
    0x4242_4242,
    0x4442_4442,
    0x4444_4444,
    0x8444_8444,
    0x8484_8484,
    0x8884_8884,
    0x8888_8888,
    0x8888_8888,
    0x8888_8888,
    0x8888_8888,
];

fn incremento(ritmo: u32, paso: u32) -> u32 {
    let t = match ritmo {
        0 | 1 => 0,
        2..=5 => 0x1010_1010,
        6 | 7 => 0x1110_1110,
        ..48 => [0x1010_1010, 0x1011_1010, 0x1110_1110, 0x1111_1110][(ritmo & 3) as usize],
        r => SUBE[(r - 48) as usize],
    };
    t >> (4 * paso) & 15
}

const DESAFINA: [[u8; 4]; 32] = [
    [0, 0, 1, 2],
    [0, 0, 1, 2],
    [0, 0, 1, 2],
    [0, 0, 1, 2],
    [0, 1, 2, 2],
    [0, 1, 2, 3],
    [0, 1, 2, 3],
    [0, 1, 2, 3],
    [0, 1, 2, 4],
    [0, 1, 3, 4],
    [0, 1, 3, 4],
    [0, 1, 3, 5],
    [0, 2, 4, 5],
    [0, 2, 4, 6],
    [0, 2, 4, 6],
    [0, 2, 5, 7],
    [0, 2, 5, 8],
    [0, 3, 6, 8],
    [0, 3, 6, 9],
    [0, 3, 7, 10],
    [0, 4, 8, 11],
    [0, 4, 8, 12],
    [0, 4, 9, 13],
    [0, 5, 10, 14],
    [0, 5, 11, 16],
    [0, 6, 12, 17],
    [0, 6, 13, 19],
    [0, 7, 14, 20],
    [0, 8, 16, 22],
    [0, 8, 16, 22],
    [0, 8, 16, 22],
    [0, 8, 16, 22],
];

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Fase {
    /// Solo el YM2413: baja lo que sonara antes de atacar.
    Hunde,
    Ataca,
    Decae,
    Sostiene,
    Suelta,
}

#[derive(Clone, Copy)]
struct Op {
    fase: u32,
    nivel: u16,
    estado: Fase,
    pulsada: bool,
    /// Lo que toca según los registros.
    toca: bool,
    // Lo que sale de los registros, calculado una vez.
    paso: u32,
    vibra: bool,
    total: u32,
    sostenido: u16,
    ritmos: [u8; 5],
    media: bool,
    tiembla: bool,
}

const NUEVO: Op = Op {
    fase: 0,
    nivel: CALLADO,
    estado: Fase::Suelta,
    pulsada: false,
    toca: false,
    paso: 0,
    vibra: false,
    total: 0,
    sostenido: 0,
    ritmos: [0; 5],
    media: false,
    tiembla: false,
};

fn ritmo(crudo: u32, por_altura: u32) -> u8 {
    if crudo == 0 {
        0
    } else {
        (crudo + por_altura).min(63) as u8
    }
}

impl Op {
    fn atacar(&mut self) {
        if self.estado != Fase::Ataca {
            self.estado = Fase::Ataca;
            self.fase = 0;
            if self.ritmos[1] >= DE_GOLPE {
                self.nivel = 0;
            }
        }
    }

    fn pulsar(&mut self, hunde: bool) {
        if self.toca == self.pulsada {
            return;
        }
        self.pulsada = self.toca;
        if !self.pulsada {
            self.estado = Fase::Suelta;
        } else if hunde && self.nivel < 0x1F0 {
            self.estado = Fase::Hunde;
        } else {
            self.atacar();
        }
    }

    /// Un paso de la envolvente del YM2151.
    fn envolver(&mut self, cuenta: u32) {
        if self.estado == Fase::Ataca && self.nivel == 0 {
            self.estado = Fase::Decae;
        }
        if self.estado == Fase::Decae && self.nivel >= self.sostenido {
            self.estado = Fase::Sostiene;
        }
        let ritmo = u32::from(self.ritmos[self.estado as usize]);
        let mueve = ritmo >> 2;
        let cuenta = cuenta << mueve;
        if cuenta & 0x7FF != 0 {
            return;
        }
        let mas = incremento(ritmo, cuenta >> mueve.max(11) & 7);
        if self.estado == Fase::Ataca {
            if ritmo < u32::from(DE_GOLPE) {
                let n = i32::from(self.nivel);
                self.nivel = (n + ((!n * mas as i32) >> 4)).max(0) as u16;
            }
        } else {
            self.nivel = (self.nivel + mas as u16).min(CALLADO);
        }
    }

    /// Un paso de la envolvente del YM2413, que es de siete bits.
    fn envolver_corta(&mut self, cuenta: u32) {
        if self.nivel >= 0x7C << 2 && self.estado != Fase::Ataca {
            self.nivel = CALLADO;
        }
        let mut n = i32::from(self.nivel >> 2);
        if self.estado == Fase::Ataca && n == 0 {
            self.estado = Fase::Decae;
        }
        if self.estado == Fase::Decae && n >> 3 == i32::from(self.sostenido) {
            self.estado = Fase::Sostiene;
        }
        let mut ritmo = u32::from(self.ritmos[self.estado as usize]);
        let finos = if ritmo < 48 { 13 } else { 11 };
        let ataca = self.estado == Fase::Ataca;
        if ritmo >= 48 && !ataca {
            ritmo -= 8;
        }
        let seguidos = if ataca && ritmo < 48 { 4 } else { 1 };
        let mueve = ritmo >> 2;
        let cuenta = cuenta << mueve;
        if cuenta & ((1 << finos) - 1) >= seguidos << mueve {
            return;
        }
        let mas = incremento(ritmo, cuenta >> mueve.max(finos) & 7) as i32;
        if ataca {
            if ritmo < u32::from(DE_GOLPE) {
                n = (n + ((!n * mas) >> 4)).max(0);
            }
        } else {
            n = (n + mas).min(0x7F);
        }
        self.nivel = (n << 2) as u16;
    }

    fn atenuado(&self, temblor: u32) -> u32 {
        let t = if self.tiembla { temblor } else { 0 };
        (u32::from(self.nivel) + t + self.total).min(u32::from(CALLADO))
    }

    fn onda(&self, fase: u32, temblor: u32) -> i32 {
        if self.nivel > SIN_OIRSE {
            return 0;
        }
        let fase = fase & 0x3FF;
        let abajo = fase & 0x200 != 0;
        let i = if fase & 0x100 != 0 { !fase } else { fase } & 0xFF;
        // En la media onda, la mitad de abajo se queda en el primer punto, que casi no suena.
        let i = if self.media && abajo { 0 } else { i };
        let a = u32::from(SENO[i as usize]) + (self.atenuado(temblor) << 2);
        let v = i32::from(POTENCIA[(a & 0xFF) as usize]) >> (a >> 8).min(31);
        if abajo && !self.media { -v } else { v }
    }

    /// La fase con la precisión que ve la tabla.
    fn donde(&self) -> i32 {
        (self.fase >> 10) as i32
    }
}

/// Los operadores de un canal, en el orden en que se encadenan.
const ORDEN: [usize; 4] = [0, 16, 8, 24];

/// El YM2151.
pub struct Opm {
    r: [u8; 256],
    vibrato: u8,
    ops: [Op; 32],
    eco: [[i32; 3]; 8],
    cuenta: u32,
    lfo: u32,
    ruido: u32,
    cuenta_ruido: u8,
    sale_ruido: bool,
    onda_ruido: u8,
    cambia: bool,
}

impl Opm {
    pub fn nuevo() -> Self {
        let mut r = [0; 256];
        r[0x20..0x28].fill(0xC0);
        Self {
            r,
            vibrato: 0,
            ops: [NUEVO; 32],
            eco: [[0; 3]; 8],
            cuenta: 0,
            lfo: 0,
            ruido: 1,
            cuenta_ruido: 0,
            sale_ruido: false,
            onda_ruido: 0,
            cambia: true,
        }
    }

    pub fn escribir(&mut self, r: u8, v: u8) {
        self.cambia = true;
        match r {
            0x19 if v & 0x80 != 0 => self.vibrato = v & 0x7F,
            0x08 => {
                for (n, o) in ORDEN.iter().enumerate() {
                    self.ops[o + usize::from(v & 7)].toca = v >> (3 + n) & 1 != 0;
                }
            }
            _ => self.r[usize::from(r)] = v,
        }
    }

    fn avance(&self, op: usize, vibra: i32) -> u32 {
        let canal = op & 7;
        let codigo =
            u32::from(self.r[0x28 + canal] & 0x7F) << 6 | u32::from(self.r[0x30 + canal]) >> 2;
        let mut mas = [0, 384, 500, 608][usize::from(self.r[0xC0 + op] >> 6)];
        let sensible = self.r[0x38 + canal] >> 4 & 7;
        mas += match sensible {
            0 => 0,
            1..=5 => vibra >> (6 - sensible),
            _ => vibra << (sensible - 5),
        };
        let mut octava = (codigo >> 10 & 7) as i32;
        let nota = (codigo >> 6 & 15) as i32 - (codigo >> 8 & 3) as i32;
        let mut f = (nota << 6 | (codigo & 63) as i32) + mas;
        while f < 0 {
            f += 768;
            octava -= 1;
        }
        while f >= 768 {
            f -= 768;
            octava += 1;
        }
        let paso = match octava {
            ..0 => ALTURAS[0] >> 7,
            8.. => ALTURAS[767],
            o => ALTURAS[f as usize] >> (7 - o),
        };
        let d = self.r[0x40 + op];
        let desafina = i32::from(DESAFINA[(codigo >> 8 & 31) as usize][usize::from(d >> 4 & 3)]);
        let paso = paso as i32 + if d & 0x40 != 0 { -desafina } else { desafina };
        let veces = (i32::from(d & 15) * 2).max(1);
        ((paso * veces) >> 1) as u32
    }

    fn preparar(&mut self) {
        for i in 0..32 {
            let altura = u32::from(self.r[0x28 + (i & 7)] & 0x7F) >> 2;
            let por_altura = altura >> (self.r[0x80 + i] >> 6 ^ 3);
            let de = |r: usize, bits: u8| u32::from(self.r[r + i] & bits);
            let sostenido = self.r[0xE0 + i] >> 4;
            let ritmos = [
                0,
                ritmo(de(0x80, 31) * 2, por_altura),
                ritmo(de(0xA0, 31) * 2, por_altura),
                ritmo(de(0xC0, 31) * 2, por_altura),
                ritmo(de(0xE0, 15) * 4 + 2, por_altura),
            ];
            let paso = self.avance(i, 0);
            let o = &mut self.ops[i];
            o.ritmos = ritmos;
            o.paso = paso;
            o.vibra = self.vibrato != 0 && self.r[0x38 + (i & 7)] & 0x70 != 0;
            o.total = u32::from(self.r[0x60 + i] & 0x7F) << 3;
            o.sostenido = if sostenido == 15 {
                31 << 5
            } else {
                u16::from(sostenido) << 5
            };
            o.tiembla = self.r[0xA0 + i] & 0x80 != 0;
            o.pulsar(false);
        }
    }

    /// Una muestra: el chip hace una cada 64 vueltas de su reloj.
    pub fn paso(&mut self) -> [i32; 2] {
        if self.cambia {
            self.cambia = false;
            self.preparar();
        }
        self.cuenta += 1;
        if self.cuenta & 3 == 3 {
            self.cuenta += 1;
        }
        let vibra = self.oscilar();
        let mut sale = [0; 2];
        for c in 0..8 {
            let e = &mut self.eco[c];
            (e[0], e[1]) = (e[1], e[2]);
            for o in ORDEN {
                let i = o + c;
                if self.cuenta & 3 == 0 {
                    self.ops[i].envolver(self.cuenta >> 2);
                }
                let paso = if self.ops[i].vibra {
                    self.avance(i, vibra.1)
                } else {
                    self.ops[i].paso
                };
                self.ops[i].fase = self.ops[i].fase.wrapping_add(paso);
            }
            let v = self.canal(c, vibra.0);
            for (lado, s) in sale.iter_mut().enumerate() {
                if self.r[0x20 + c] >> (6 + lado) & 1 != 0 {
                    *s += v;
                }
            }
        }
        sale
    }

    /// El oscilador lento y el ruido: cuánto tiembla el volumen y cuánto el tono.
    fn oscilar(&mut self) -> (u32, i32) {
        let cada = self.r[0x0F] & 31 ^ 31;
        for _ in 0..2 {
            let bit = (self.ruido >> 17 ^ self.ruido >> 14) & 1 ^ 1;
            self.ruido = self.ruido << 1 | bit;
            if self.cuenta_ruido >= cada {
                self.cuenta_ruido = 0;
                self.sale_ruido = self.ruido >> 17 & 1 != 0;
            } else {
                self.cuenta_ruido += 1;
            }
        }
        let r = u32::from(self.r[0x18]);
        self.lfo = self.lfo.wrapping_add((0x10 | r & 15) << (r >> 4));
        if self.r[1] & 2 != 0 {
            self.lfo = 0;
        }
        let i = (self.lfo >> 22) as u8;
        if self.lfo >> 14 & 0xFF == 0 {
            self.onda_ruido = (self.ruido >> 17) as u8;
        }
        let (am, pm) = match self.r[0x1B] & 3 {
            0 => (!i, i),
            1 if i & 0x80 != 0 => (0, 0x80),
            1 => (0xFF, 0x7F),
            2 => {
                let am = if i & 0x80 != 0 { i << 1 } else { !i << 1 };
                (am, if i & 0x40 != 0 { am } else { !am })
            }
            _ => (self.onda_ruido, self.onda_ruido),
        };
        (
            (u32::from(am) * u32::from(self.r[0x19] & 0x7F)) >> 7,
            (i32::from(pm as i8) * i32::from(self.vibrato)) >> 7,
        )
    }

    fn canal(&mut self, c: usize, temblor: u32) -> i32 {
        // De dónde sale lo que empuja a cada uno de los tres últimos, y cuáles de los tres primeros se oyen.
        const FORMAS: [([usize; 3], [bool; 3]); 8] = [
            ([1, 2, 3], [false; 3]),
            ([0, 5, 3], [false; 3]),
            ([0, 2, 6], [false; 3]),
            ([1, 0, 7], [false; 3]),
            ([1, 0, 3], [false, true, false]),
            ([1, 1, 1], [false, true, true]),
            ([1, 0, 0], [false, true, true]),
            ([0, 0, 0], [true, true, true]),
        ];
        let sensible = self.r[0x38 + c] & 3;
        let am = if sensible == 0 {
            0
        } else {
            temblor << (sensible - 1)
        };
        let forma = self.r[0x20 + c];
        let vuelve = forma >> 3 & 7;
        let e = self.eco[c];
        let empuje = if vuelve == 0 {
            0
        } else {
            (e[0] + e[1]) >> (10 - vuelve)
        };
        let op = |n: usize| &self.ops[ORDEN[n] + c];
        let suena = |n: usize, empuje: i32| op(n).onda((op(n).donde() + empuje) as u32, am);
        let mut o = [0; 8];
        o[1] = suena(0, empuje);
        let (de, se_oyen) = FORMAS[usize::from(forma & 7)];
        o[2] = suena(1, o[de[0]] >> 1);
        o[5] = o[1] + o[2];
        o[3] = suena(2, o[de[1]] >> 1);
        o[6] = o[1] + o[3];
        o[7] = o[2] + o[3];
        let mut v = if c == 7 && self.r[0x0F] & 0x80 != 0 {
            let n = ((op(3).atenuado(am) ^ 0x3FF) << 1) as i32;
            if self.sale_ruido { -n } else { n }
        } else {
            suena(3, o[de[2]] >> 1)
        };
        for n in 0..3 {
            if se_oyen[n] {
                v += o[n + 1];
            }
        }
        self.eco[c][2] = o[1];
        v.clamp(-32_768, 32_767)
    }
}

/// Los quince instrumentos del YM2413 y los tres de percusión: medidos de oído por D. Viens y H. Lamontagne, y
/// publicados para que se usen.
const INSTRUMENTOS: [[u8; 8]; 18] = [
    [0x71, 0x61, 0x1E, 0x17, 0xEF, 0x7F, 0x00, 0x17],
    [0x13, 0x41, 0x1A, 0x0D, 0xF8, 0xF7, 0x23, 0x13],
    [0x13, 0x01, 0x99, 0x00, 0xF2, 0xC4, 0x11, 0x23],
    [0x31, 0x61, 0x0E, 0x07, 0x98, 0x64, 0x70, 0x27],
    [0x22, 0x21, 0x1E, 0x06, 0xBF, 0x76, 0x00, 0x28],
    [0x31, 0x22, 0x16, 0x05, 0xE0, 0x71, 0x0F, 0x18],
    [0x21, 0x61, 0x1D, 0x07, 0x82, 0x8F, 0x10, 0x07],
    [0x23, 0x21, 0x2D, 0x14, 0xFF, 0x7F, 0x00, 0x07],
    [0x41, 0x61, 0x1B, 0x06, 0x64, 0x65, 0x10, 0x17],
    [0x61, 0x61, 0x0B, 0x18, 0x85, 0xFF, 0x81, 0x07],
    [0x13, 0x01, 0x83, 0x11, 0xFA, 0xE4, 0x10, 0x04],
    [0x17, 0x81, 0x23, 0x07, 0xF8, 0xF8, 0x22, 0x12],
    [0x61, 0x50, 0x0C, 0x05, 0xF2, 0xF5, 0x29, 0x42],
    [0x01, 0x01, 0x54, 0x03, 0xC3, 0x92, 0x03, 0x02],
    [0x41, 0x41, 0x89, 0x03, 0xF1, 0xE5, 0x11, 0x13],
    [0x01, 0x01, 0x18, 0x0F, 0xDF, 0xF8, 0x6A, 0x6D],
    [0x01, 0x01, 0x00, 0x00, 0xC8, 0xD8, 0xA7, 0x48],
    [0x05, 0x01, 0x00, 0x00, 0xF8, 0xAA, 0x59, 0x55],
];

/// El YM2413.
pub struct Opll {
    r: [u8; 64],
    ops: [Op; 18],
    eco: [[i32; 3]; 9],
    cuenta: u32,
    lfo_am: u16,
    lfo_pm: u16,
    ruido: u32,
    cambia: bool,
}

impl Opll {
    pub fn nuevo() -> Self {
        Self {
            r: [0; 64],
            ops: [NUEVO; 18],
            eco: [[0; 3]; 9],
            cuenta: 0,
            lfo_am: 0,
            lfo_pm: 0,
            ruido: 1,
            cambia: true,
        }
    }

    fn percusion(&self) -> bool {
        self.r[0x0E] & 0x20 != 0
    }

    pub fn escribir(&mut self, r: u8, v: u8) {
        if let Some(suyo) = self.r.get_mut(usize::from(r)) {
            *suyo = v;
            self.cambia = true;
        }
    }

    fn avance(&self, i: usize, vibra: u32) -> u32 {
        let c = i / 2;
        let bloque = u32::from(self.r[0x20 + c] & 15) << 9 | u32::from(self.r[0x10 + c]) << 1;
        let mut nota = (bloque & 0x3FF) << 2;
        // Ocho pasos de vibrato, y cuánto en función de la nota.
        const CUANTO: [i32; 8] = [8, 4, 0, -4, -8, -4, 0, 4];
        nota = nota
            .wrapping_add_signed((CUANTO[(vibra & 7) as usize] * ((bloque >> 7 & 7) as i32)) >> 1);
        let m = u32::from(self.instrumento(c)[i & 1] & 15);
        let veces = ((m & 14 | 0xC2AA >> m & 1) * 2).max(1);
        let paso = (nota & 0xFFF) << (bloque >> 10) >> 2;
        (paso * veces) >> 1
    }

    fn instrumento(&self, c: usize) -> [u8; 8] {
        if self.percusion() && c >= 6 {
            return INSTRUMENTOS[9 + c];
        }
        match self.r[0x30 + c] >> 4 {
            0 => std::array::from_fn(|i| self.r[i]),
            n => INSTRUMENTOS[usize::from(n) - 1],
        }
    }

    fn preparar(&mut self) {
        const POR_ALTURA: [i32; 16] = [
            0, 24, 32, 37, 40, 43, 45, 47, 48, 50, 51, 52, 53, 54, 55, 56,
        ];
        let percusion = self.percusion();
        for i in 0..18 {
            let (c, lleva) = (i / 2, i & 1 == 1);
            let ins = self.instrumento(c);
            let alto = self.r[0x20 + c];
            let bloque = u32::from(alto & 15) << 8 | u32::from(self.r[0x10 + c]);
            let b = ins[i & 1];
            let volumen = self.r[0x30 + c] >> if lleva { 0 } else { 4 } & 15;
            let mut total = if lleva || percusion && c >= 7 {
                u32::from(volumen) * 4
            } else {
                u32::from(ins[2] & 0x3F)
            } << 3;
            let ksl = ins[2 + (i & 1)] >> 6;
            if ksl != 0 {
                let a =
                    POR_ALTURA[(bloque >> 5 & 15) as usize] - 8 * (7 - (bloque >> 9 & 7) as i32);
                total += (a.max(0) as u32) << ksl;
            }
            let por_altura = (bloque >> 8 & 15) >> if b & 0x10 != 0 { 0 } else { 2 };
            let (ar_dr, sl_rr) = (ins[4 + (i & 1)], ins[6 + (i & 1)]);
            let (rr, aguanta) = (u32::from(sl_rr & 15), b & 0x20 != 0);
            let pedal = alto & 0x20 != 0;
            let sostiene = if aguanta { 0 } else { rr };
            let mut suelta = match (pedal, aguanta) {
                (true, _) => 5,
                (_, true) => rr,
                _ => 7,
            };
            if !lleva {
                if !(percusion && c >= 7) {
                    suelta = 0;
                } else if !aguanta && !pedal {
                    suelta = rr;
                }
            }
            let ritmos = [
                48,
                u32::from(ar_dr >> 4) * 4,
                u32::from(ar_dr & 15) * 4,
                sostiene * 4,
                suelta * 4,
            ]
            .map(|r| ritmo(r, por_altura));
            let tecla = alto & 0x10 != 0;
            let golpe = percusion
                && match i {
                    12 | 13 => self.r[0x0E] & 0x10 != 0,
                    14 => self.r[0x0E] & 1 != 0,
                    15 => self.r[0x0E] & 8 != 0,
                    16 => self.r[0x0E] & 4 != 0,
                    17 => self.r[0x0E] & 2 != 0,
                    _ => false,
                };
            let paso = self.avance(i, 0);
            let o = &mut self.ops[i];
            o.ritmos = ritmos;
            o.paso = paso;
            o.vibra = b & 0x40 != 0;
            o.tiembla = b & 0x80 != 0;
            o.total = total;
            o.sostenido = u16::from(sl_rr >> 4);
            o.media = ins[3] >> (3 + (i & 1)) & 1 != 0;
            o.toca = tecla || golpe;
            o.pulsar(true);
        }
    }

    /// Una muestra: el chip hace una cada 72 vueltas de su reloj.
    pub fn paso(&mut self) -> i32 {
        if self.cambia {
            self.cambia = false;
            self.preparar();
        }
        self.cuenta = self.cuenta.wrapping_add(1);
        self.ruido = self.ruido << 1
            | (self.ruido >> 23 ^ self.ruido >> 9 ^ self.ruido >> 8 ^ self.ruido >> 1) & 1;
        self.lfo_am = (self.lfo_am + 1) % (210 * 64);
        self.lfo_pm = self.lfo_pm.wrapping_add(1);
        let am = u32::from(self.lfo_am / 64);
        let am = (if am < 105 { am } else { 210 - am }) >> 2 << 1;
        let vibra = u32::from(self.lfo_pm >> 10 & 7);
        for i in 0..18 {
            self.ops[i].envolver_corta(self.cuenta);
            let o = self.ops[i];
            if o.estado == Fase::Hunde && o.nivel >= 0x1F0 {
                self.ops[i].atacar();
            }
            let paso = if o.vibra {
                self.avance(i, vibra)
            } else {
                o.paso
            };
            let o = &mut self.ops[i];
            o.fase = o.fase.wrapping_add(paso);
        }
        let percusion = self.percusion();
        let mut suma = 0;
        for c in 0..9 {
            let e = &mut self.eco[c];
            (e[0], e[1]) = (e[1], e[2]);
            if percusion && c >= 7 {
                continue;
            }
            let e = *e;
            let vuelve = self.instrumento(c)[3] & 7;
            let empuje = if vuelve == 0 {
                0
            } else {
                (e[0] + e[1]) >> (10 - vuelve)
            };
            let (m, l) = (self.ops[c * 2], self.ops[c * 2 + 1]);
            let uno = m.onda((m.donde() + empuje) as u32, am);
            self.eco[c][2] = uno;
            // El que empuja va una muestra por detrás.
            let v = l.onda((l.donde() + (e[1] >> 1)) as u32, am) >> 5;
            suma += if percusion && c == 6 { v * 2 } else { v };
        }
        if percusion {
            let (a, b) = (self.ops[14].donde() as u32, self.ops[17].donde() as u32);
            let elige = (a >> 2 ^ a >> 7) & 1 | a >> 3 & 1 | (b >> 5 ^ b >> 3) & 1;
            let ruido = self.ruido >> 23 & 1;
            let platillo = self.ops[14].onda(elige << 9 | 0xD0 >> (2 * (ruido ^ elige)), am);
            let caja = self.ops[15].onda(0x100 << (a >> 8 & 1) ^ ruido << 8, am);
            let timbal = self.ops[16].onda(b_de(&self.ops[16]), am);
            let plato = self.ops[17].onda(0x100 | elige << 9, am);
            suma += ((platillo >> 5) + (caja >> 5) + (timbal >> 5) + (plato >> 5)) * 2;
        }
        suma * 128 / 9
    }
}

fn b_de(o: &Op) -> u32 {
    o.donde() as u32
}
