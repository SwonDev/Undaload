//! El AY-3-8910 y su hermano el YM2149: tres voces cuadradas, un ruido y una envolvente. El de Spectrum, Amstrad, MSX y
//! Atari ST.

/// Lo que da cada nivel de volumen, medido en el chip.
const NIVELES: [f32; 16] = [
    0.0, 0.01, 0.0145, 0.0211, 0.0307, 0.0455, 0.0645, 0.1074, 0.1266, 0.205, 0.2922, 0.3728,
    0.4925, 0.6353, 0.8056, 1.0,
];

/// Un AY. Cada paso es la octava parte de su reloj.
pub struct Ay {
    r: [u8; 16],
    cuenta: [u16; 3],
    alto: [bool; 3],
    cuenta_ruido: u16,
    ruido: u32,
    cuenta_env: u32,
    paso_env: u8,
    sube: bool,
    quieta: bool,
    medio: bool,
    pub reparto: [[f32; 2]; 3],
}

impl Ay {
    pub fn nuevo() -> Self {
        Self {
            r: [0, 0, 0, 0, 0, 0, 0, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0],
            cuenta: [0; 3],
            alto: [false; 3],
            cuenta_ruido: 0,
            ruido: 1,
            cuenta_env: 0,
            paso_env: 0,
            sube: false,
            quieta: true,
            medio: false,
            reparto: [[1.0; 2]; 3],
        }
    }

    pub fn escribir(&mut self, r: u8, v: u8) {
        let r = usize::from(r & 15);
        self.r[r] = v;
        if r == 13 {
            self.cuenta_env = 0;
            self.paso_env = 0;
            self.quieta = false;
            self.sube = v & 4 != 0;
        }
    }

    pub fn leer(&self, r: u8) -> u8 {
        self.r[usize::from(r & 15)]
    }

    /// Un octavo de reloj, y lo que suena: entre 0 y 1 por voz.
    pub fn paso(&mut self) -> [f32; 2] {
        for n in 0..3 {
            let periodo =
                (u16::from(self.r[n * 2]) | u16::from(self.r[n * 2 + 1] & 15) << 8).max(1);
            self.cuenta[n] += 1;
            if self.cuenta[n] >= periodo {
                self.cuenta[n] = 0;
                self.alto[n] = !self.alto[n];
            }
        }
        self.medio = !self.medio;
        if self.medio {
            self.cuenta_ruido += 1;
            if self.cuenta_ruido >= u16::from(self.r[6] & 31).max(1) {
                self.cuenta_ruido = 0;
                let bit = (self.ruido ^ self.ruido >> 3) & 1;
                self.ruido = self.ruido >> 1 | bit << 16;
            }
            let periodo = u32::from(self.r[11]) | u32::from(self.r[12]) << 8;
            self.cuenta_env += 1;
            if self.cuenta_env >= periodo.max(1) {
                self.cuenta_env = 0;
                self.envolver();
            }
        }
        let mut sale = [0.0; 2];
        for n in 0..3 {
            let mezcla = self.r[7] >> n;
            let suena =
                (self.alto[n] || mezcla & 1 != 0) && (self.ruido & 1 != 0 || mezcla & 8 != 0);
            if !suena {
                continue;
            }
            let v = self.r[8 + n];
            let nivel = if v & 16 != 0 {
                if self.sube {
                    self.paso_env
                } else {
                    15 - self.paso_env
                }
            } else {
                v & 15
            };
            for (s, g) in sale.iter_mut().zip(self.reparto[n]) {
                *s += NIVELES[usize::from(nivel)] * g;
            }
        }
        sale
    }

    fn envolver(&mut self) {
        if self.quieta {
            return;
        }
        if self.paso_env < 15 {
            self.paso_env += 1;
            return;
        }
        let forma = self.r[13];
        let (sigue, alterna, para) = (forma & 8 != 0, forma & 2 != 0, forma & 1 != 0);
        if !sigue {
            // Las que no siguen acaban calladas.
            (self.sube, self.paso_env, self.quieta) = (true, 0, true);
        } else if para {
            // Se queda donde ha llegado o, si alterna, en la otra punta.
            self.quieta = true;
            self.sube ^= alterna;
        } else {
            self.paso_env = 0;
            self.sube ^= alterna;
        }
    }
}
