//! El sonido de la Nintendo DS: dieciséis voces que tocan grabaciones, ondas cuadradas o ruido. Escrito desde la
//! documentación pública de la consola.

/// Lo que da el reloj del sonido en un segundo.
pub const RELOJ: f64 = 16_756_991.0;
pub const RITMO: u32 = 44_100;

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Clase {
    #[default]
    De8,
    De16,
    Adpcm,
    /// Cuadrada, si la voz sabe, o ruido.
    Hecha,
}

#[derive(Clone, Copy, Default)]
pub struct Voz {
    pub suena: bool,
    pub clase: Clase,
    pub ciclo: u8,
    pub repite: bool,
    /// Dónde está la grabación, dónde vuelve y cuánto dura, en bytes.
    pub desde: u32,
    pub vuelve: u32,
    pub mide: u32,
    /// Vueltas del reloj por cada muestra.
    pub periodo: u32,
    pub volumen: f32,
    /// De qué lado cae: 0 es la izquierda y 127, la derecha.
    pub lado: u8,
    fase: f64,
    va: u32,
    ahora: f32,
    sigue: f32,
    /// Del ADPCM: lo último, cuánto se mueve y cómo estaba donde vuelve.
    muestra: i32,
    indice: i32,
    al_volver: (i32, i32),
    ruido: u16,
}

const PASOS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10_442, 11_487, 12_635, 13_899, 15_289, 16_818, 18_500, 20_350, 22_385, 24_623, 27_086, 29_794,
    32_767,
];

/// La memoria de donde salen las grabaciones.
pub trait Memoria {
    fn byte(&self, a: u32) -> u8;
}

impl Voz {
    /// La pone a sonar desde el principio.
    pub fn empezar(&mut self, m: &impl Memoria) {
        self.suena = true;
        (self.fase, self.va, self.ruido) = (0.0, 0, 0x7FFF);
        (self.ahora, self.sigue) = (0.0, 0.0);
        if self.clase == Clase::Adpcm {
            let b = |i: u32| m.byte(self.desde.wrapping_add(i));
            self.muestra = i16::from_le_bytes([b(0), b(1)]).into();
            self.indice = i32::from(b(2) & 0x7F).min(88);
            self.va = 8;
        }
        self.sigue = self.otra(m);
    }

    /// La muestra siguiente, y avanza. En ADPCM se cuenta en medios bytes.
    fn otra(&mut self, m: &impl Memoria) -> f32 {
        let (fin, vuelve) = match self.clase {
            Clase::Adpcm => (self.mide.saturating_mul(2), self.vuelve.saturating_mul(2)),
            Clase::De16 => (self.mide / 2, self.vuelve / 2),
            _ => (self.mide, self.vuelve),
        };
        if self.clase == Clase::Hecha {
            return 0.0;
        }
        if self.va >= fin {
            if !self.repite || vuelve >= fin {
                self.suena = false;
                return 0.0;
            }
            self.va = vuelve;
            (self.muestra, self.indice) = self.al_volver;
        }
        let i = self.va;
        self.va += 1;
        let en = |i: u32| m.byte(self.desde.wrapping_add(i));
        match self.clase {
            Clase::De8 => f32::from(en(i) as i8) / 128.0,
            Clase::De16 => f32::from(i16::from_le_bytes([en(i * 2), en(i * 2 + 1)])) / 32_768.0,
            _ => {
                if i == vuelve {
                    self.al_volver = (self.muestra, self.indice);
                }
                let n = i32::from(en(i / 2) >> (4 * (i & 1)) & 15);
                let paso = PASOS[self.indice as usize];
                let mut d = paso >> 3;
                for (bit, mueve) in [(1, 2), (2, 1), (4, 0)] {
                    if n & bit != 0 {
                        d += paso >> mueve;
                    }
                }
                let v = if n & 8 != 0 {
                    self.muestra - d
                } else {
                    self.muestra + d
                };
                self.muestra = v.clamp(-0x7FFF, 0x7FFF);
                let mas = [-1, -1, -1, -1, 2, 4, 6, 8][(n & 7) as usize];
                self.indice = (self.indice + mas).clamp(0, 88);
                self.muestra as f32 / 32_768.0
            }
        }
    }

    /// Lo que suena en una muestra de las que salen.
    pub fn paso(&mut self, m: &impl Memoria, de_ruido: bool) -> f32 {
        let avanza = RELOJ / f64::from(self.periodo.max(16)) / f64::from(RITMO);
        if self.clase == Clase::Hecha {
            return self.hecha(avanza, de_ruido);
        }
        self.fase += avanza;
        while self.fase >= 1.0 && self.suena {
            self.fase -= 1.0;
            self.ahora = self.sigue;
            self.sigue = self.otra(m);
        }
        self.ahora + (self.sigue - self.ahora) * self.fase.min(1.0) as f32
    }

    /// La cuadrada y el ruido, de media: así no chirrían.
    fn hecha(&mut self, avanza: f64, de_ruido: bool) -> f32 {
        let (mut queda, mut suma) = (avanza, 0.0);
        while queda > 0.0 {
            let trozo = queda.min(1.0 - self.fase);
            let alto = if de_ruido {
                self.ruido & 1 == 0
            } else {
                self.va & 7 >= 7 - u32::from(self.ciclo & 7) && self.ciclo & 7 != 7
            };
            suma += if alto { trozo } else { -trozo };
            queda -= trozo;
            self.fase += trozo;
            if self.fase >= 1.0 - 1e-9 {
                self.fase = 0.0;
                self.va = self.va.wrapping_add(1);
                let sale = self.ruido & 1 != 0;
                self.ruido = self.ruido >> 1 ^ if sale { 0x6000 } else { 0 };
            }
        }
        (suma / avanza) as f32
    }
}

/// Junta las voces. Las seis de antes de las dos últimas saben hacer ondas cuadradas, y esas dos, ruido.
pub fn mezclar(voces: &mut [Voz; 16], m: &impl Memoria) -> [f32; 2] {
    let mut suma = [0.0; 2];
    for (n, v) in voces.iter_mut().enumerate() {
        if !v.suena {
            continue;
        }
        let s = v.paso(m, n >= 14) * v.volumen;
        let lado = f32::from(v.lado) / 127.0;
        suma[0] += s * (1.0 - lado);
        suma[1] += s * lado;
    }
    suma
}
