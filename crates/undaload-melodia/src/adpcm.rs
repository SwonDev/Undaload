//! El sonido grabado de los chips de Yamaha de la Neo Geo y el PC-88. Adaptado de `ymfm`, de Aaron Giles, que es BSD de
//! tres cláusulas: su licencia está en `licencias/ymfm.txt`.

/// Lo que cambia cada paso, que también usa el MSM6295 de Oki.
pub const PASOS: [i32; 49] = [
    16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130,
    143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796,
    876, 963, 1060, 1166, 1282, 1411, 1552,
];
pub const SIGUE: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];
/// En los de Yamaha los saltos grandes lo son un poco más.
const SIGUE_YAMAHA: [i32; 8] = [-1, -1, -1, -1, 2, 5, 7, 9];

#[derive(Clone, Copy, Default)]
struct Voz {
    suena: bool,
    baja: bool,
    byte: u8,
    donde: u32,
    valor: i32,
    paso: i32,
}

/// Seis voces de ritmo fijo.
#[derive(Default)]
pub struct AdpcmA {
    r: Vec<u8>,
    voces: [Voz; 6],
}

impl AdpcmA {
    pub fn nuevo() -> Self {
        let mut r = vec![0; 0x30];
        r[8..14].fill(0xDF);
        Self {
            r,
            voces: Default::default(),
        }
    }

    pub fn escribir(&mut self, r: u8, v: u8) {
        let Some(suyo) = self.r.get_mut(usize::from(r)) else {
            return;
        };
        *suyo = v;
        if r == 0 {
            for n in 0..6 {
                if v >> n & 1 != 0 {
                    self.voces[n] = Voz {
                        suena: v & 0x80 == 0,
                        donde: self.direccion(0x10 + n) << 8,
                        ..Voz::default()
                    };
                }
            }
        }
    }

    fn direccion(&self, r: usize) -> u32 {
        u32::from(self.r[r]) | u32::from(self.r[r + 8]) << 8
    }

    pub fn paso(&mut self, rom: &[u8]) -> [i32; 2] {
        let mut sale = [0; 2];
        for n in 0..6 {
            let fin = (self.direccion(0x20 + n) + 1) << 8;
            let v = &mut self.voces[n];
            if !v.suena {
                continue;
            }
            let dato = if v.baja {
                v.byte & 15
            } else {
                if (v.donde ^ fin) & 0xF_FFFF == 0 {
                    v.suena = false;
                    continue;
                }
                v.byte = rom.get(v.donde as usize).copied().unwrap_or(0);
                v.donde += 1;
                v.byte >> 4
            };
            v.baja = !v.baja;
            let delta = (2 * i32::from(dato & 7) + 1) * PASOS[v.paso as usize] / 8;
            v.valor = (v.valor + if dato & 8 != 0 { -delta } else { delta }) & 0xFFF;
            v.paso = (v.paso + SIGUE_YAMAHA[usize::from(dato & 7)]).clamp(0, 48);
            let nivel = self.r[8 + n];
            let menos = u32::from(nivel & 31 ^ 31) + u32::from(self.r[1] & 63 ^ 63);
            if menos >= 63 {
                continue;
            }
            // Los doce bits, con su signo, arriba del todo.
            let valor = i32::from((v.valor << 4) as i16) * (15 - (menos & 7) as i32);
            let valor = valor >> (5 + (menos >> 3)) & !3;
            for (lado, s) in sale.iter_mut().enumerate() {
                if nivel & 0x80 >> lado != 0 {
                    *s += valor;
                }
            }
        }
        sale
    }
}

/// Una voz a cualquier ritmo.
pub struct AdpcmB {
    r: [u8; 17],
    /// Lo que mueven las direcciones; con cero, lo dice el propio chip.
    mueve: u32,
    suena: bool,
    baja: bool,
    donde: u32,
    fase: u32,
    valor: i32,
    antes: i32,
    paso: i32,
}

impl AdpcmB {
    pub fn nuevo(mueve: u32) -> Self {
        Self {
            r: [0; 17],
            mueve,
            suena: false,
            baja: false,
            donde: 0,
            fase: 0,
            valor: 0,
            antes: 0,
            paso: 127,
        }
    }

    fn par(&self, r: usize) -> u32 {
        u32::from(self.r[r]) | u32::from(self.r[r + 1]) << 8
    }

    fn mueve(&self) -> u32 {
        match self.mueve {
            0 if self.r[1] & 3 != 0 => 5,
            0 => 2,
            n => n,
        }
    }

    /// Con un byte que el programa deja en la memoria del chip, dice dónde va.
    pub fn escribir(&mut self, r: u8, v: u8) -> Option<(u32, u8)> {
        let suyo = self.r.get_mut(usize::from(r))?;
        *suyo = v;
        match r {
            0 => {
                self.donde = self.par(2) << self.mueve();
                self.suena = v & 0x81 == 0x80;
                (self.baja, self.fase, self.valor, self.antes, self.paso) = (false, 0, 0, 0, 127);
                None
            }
            8 if self.r[0] & 0xE0 == 0x60 => {
                let aqui = self.donde;
                self.donde += 1;
                Some((aqui, v))
            }
            _ => None,
        }
    }

    pub fn paso(&mut self, rom: &[u8]) -> [i32; 2] {
        const ESCALA: [i32; 8] = [57, 57, 57, 57, 77, 102, 128, 153];
        if !self.suena {
            return [0; 2];
        }
        self.fase += self.par(9);
        if self.fase >= 0x1_0000 {
            self.fase &= 0xFFFF;
            self.antes = self.valor;
            let byte = rom.get(self.donde as usize).copied().unwrap_or(0);
            let dato = if self.baja { byte & 15 } else { byte >> 4 };
            let delta = (2 * i32::from(dato & 7) + 1) * self.paso / 8;
            let delta = if dato & 8 != 0 { -delta } else { delta };
            self.valor = (self.valor + delta).clamp(-32_768, 32_767);
            self.paso = (self.paso * ESCALA[usize::from(dato & 7)] / 64).clamp(127, 24_576);
            if self.baja {
                self.donde += 1;
                if self.donde >= (self.par(4) + 1) << self.mueve() {
                    self.donde = self.par(2) << self.mueve();
                    (self.valor, self.paso) = (0, 127);
                    self.suena = self.r[0] & 0x10 != 0;
                }
            }
            self.baja = !self.baja;
        }
        let f = i64::from(self.fase);
        let v = ((i64::from(self.antes) * (0x1_0000 - f) + i64::from(self.valor) * f) >> 16) as i32;
        let v = (v * i32::from(self.r[11])) >> 9;
        [0x80, 0x40].map(|lado| if self.r[1] & lado != 0 { v } else { 0 })
    }
}
