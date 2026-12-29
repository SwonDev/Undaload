//! El chip de sonido de la Sega Saturn (YMF292): treinta y dos voces, que tocan grabaciones o se modulan entre ellas, y
//! un procesador de efectos. Es el de MAME (BSD-3-Clause, © ElSemi y R. Belmont) pasado a Rust.

use std::sync::LazyLock;

const RITMO: f64 = 44_100.0;
/// Decimales de una posición y de una amplitud.
const FINO: u32 = 12;
const UNO: i32 = 1 << FINO;
/// Los de una envolvente.
const LENTO: u32 = 16;
/// La memoria que ven el chip y su procesador.
pub const MEMORIA: usize = 512 << 10;

/// Lo que tarda cada ritmo de una envolvente en subir y en bajar, en milésimas de segundo.
const SUBIR: [f64; 64] = [
    1e5, 1e5, 8100.0, 6900.0, 6000.0, 4800.0, 4000.0, 3400.0, 3000.0, 2400.0, 2000.0, 1700.0,
    1500.0, 1200.0, 1000.0, 860.0, 760.0, 600.0, 500.0, 430.0, 380.0, 300.0, 250.0, 220.0, 190.0,
    150.0, 130.0, 110.0, 95.0, 76.0, 63.0, 55.0, 47.0, 38.0, 31.0, 27.0, 24.0, 19.0, 15.0, 13.0,
    12.0, 9.4, 7.9, 6.8, 6.0, 4.7, 3.8, 3.4, 3.0, 2.4, 2.0, 1.8, 1.6, 1.3, 1.1, 0.93, 0.85, 0.65,
    0.53, 0.44, 0.40, 0.35, 0.0, 0.0,
];
const BAJAR: [f64; 64] = [
    1e5, 1e5, 118_200.0, 101_300.0, 88_600.0, 70_900.0, 59_100.0, 50_700.0, 44_300.0, 35_500.0,
    29_600.0, 25_300.0, 22_200.0, 17_700.0, 14_800.0, 12_700.0, 11_100.0, 8900.0, 7400.0, 6300.0,
    5500.0, 4400.0, 3700.0, 3200.0, 2800.0, 2200.0, 1800.0, 1600.0, 1400.0, 1100.0, 920.0, 790.0,
    690.0, 550.0, 460.0, 390.0, 340.0, 270.0, 230.0, 200.0, 170.0, 140.0, 110.0, 98.0, 85.0, 68.0,
    57.0, 49.0, 43.0, 34.0, 28.0, 25.0, 22.0, 18.0, 14.0, 12.0, 11.0, 8.5, 7.1, 6.1, 5.4, 4.3, 3.6,
    3.1,
];
/// Las vueltas por segundo de lo que hace temblar, y cuánto mueve: el volumen, en decibelios, y el tono, en centésimas.
const TEMBLOR: [f32; 32] = [
    0.17, 0.19, 0.23, 0.27, 0.34, 0.39, 0.45, 0.55, 0.68, 0.78, 0.92, 1.10, 1.39, 1.60, 1.87, 2.27,
    2.87, 3.31, 3.92, 4.79, 6.15, 7.18, 8.60, 10.8, 14.4, 17.2, 21.5, 28.7, 43.1, 57.4, 86.1,
    172.3,
];
const TEMBLOR_VOLUMEN: [f32; 8] = [0.0, 0.4, 0.8, 1.5, 3.0, 6.0, 12.0, 24.0];
const TEMBLOR_TONO: [f32; 8] = [0.0, 7.0, 13.5, 27.0, 55.0, 112.0, 230.0, 494.0];

struct Tablas {
    /// De la envolvente a la amplitud.
    amplitud: Vec<i32>,
    subir: [i32; 64],
    bajar: [i32; 64],
    /// Por volumen, lado y nivel, lo que llega a cada altavoz.
    lados: Vec<[i32; 2]>,
}

fn decibelios(v: f32) -> f32 {
    10_f32.powf(v / 20.0)
}

static TABLAS: LazyLock<Tablas> = LazyLock::new(|| {
    let cuesta = |t: f64| (1023.0 * 1000.0 / (RITMO * t) * f64::from(1 << LENTO)) as i32;
    let suma = |n: usize, pesos: &[f32]| -> f32 {
        let puestos = pesos.iter().enumerate().filter(|(i, _)| n >> i & 1 != 0);
        puestos.map(|(_, p)| -p).sum()
    };
    let lados = (0..0x1_0000)
        .map(|i| {
            let volumen = decibelios(suma(i & 0xFF, &[0.4, 0.8, 1.5, 3.0, 6.0, 12.0, 24.0, 48.0]));
            let (lado, nivel) = (i >> 8 & 31, i >> 13);
            let baja = if lado & 15 == 15 {
                0.0
            } else {
                decibelios(suma(lado & 15, &[3.0, 6.0, 12.0, 24.0]))
            };
            let nivel = if nivel == 0 {
                0.0
            } else {
                decibelios((nivel as f32 - 7.0) * 6.0)
            };
            let entero = |v: f32| (4.0 * v * volumen * nivel * UNO as f32) as i32;
            if lado < 16 {
                [entero(baja), entero(1.0)]
            } else {
                [entero(1.0), entero(baja)]
            }
        })
        .collect();
    let mut t = Tablas {
        amplitud: (0..0x400)
            .map(|i| (decibelios(3.0 * (i as f32 - 1023.0) / 32.0) * UNO as f32) as i32)
            .collect(),
        subir: SUBIR.map(|t| if t == 0.0 { 1024 << LENTO } else { cuesta(t) }),
        bajar: BAJAR.map(cuesta),
        lados,
    };
    // Los dos primeros no se mueven nunca.
    t.subir[..2].fill(0);
    t.bajar[..2].fill(0);
    t
});

#[derive(Clone, Copy, Default, PartialEq)]
enum Fase {
    Sube,
    Baja,
    Sostiene,
    #[default]
    Suelta,
}

#[derive(Clone, Copy, Default)]
struct Voz {
    r: [u16; 16],
    suena: bool,
    atras: bool,
    va: u32,
    sigue: u32,
    paso: u32,
    fase: Fase,
    nivel: i32,
    subir: i32,
    bajar: [i32; 3],
    /// Por dónde van los temblores del tono y del volumen.
    tiembla: [u16; 2],
}

impl Voz {
    fn campo(&self, r: usize, mueve: u32, mascara: u16) -> i32 {
        (self.r[r] >> mueve & mascara).into()
    }

    fn octava(&self) -> i32 {
        (self.campo(8, 11, 15) ^ 8) - 8
    }

    fn poner_paso(&mut self) {
        let f = self.campo(8, 0, 0x3FF) as u32 + (1 << 10);
        let o = self.octava() + 2;
        self.paso = if o >= 0 { f << o } else { f >> -o };
    }

    fn empezar(&mut self) {
        let t = &*TABLAS;
        let sigue = self.campo(5, 10, 15);
        let base = if sigue == 15 {
            0
        } else {
            self.octava() + 2 * sigue + self.campo(8, 9, 1)
        };
        let en = |r: i32| (base + r * 2).clamp(0, 63) as usize;
        self.subir = t.subir[en(self.campo(4, 0, 31))];
        self.bajar = [
            t.bajar[en(self.campo(4, 6, 31))],
            t.bajar[en(self.campo(4, 11, 31))],
            t.bajar[en(self.campo(5, 0, 31))],
        ];
        (self.suena, self.atras, self.fase) = (true, false, Fase::Sube);
        (self.va, self.sigue) = (0, 1 << FINO);
        self.nivel = 0x17F << LENTO;
        self.poner_paso();
    }

    fn parar(&mut self) {
        self.suena = false;
        self.r[0] &= !0x800;
    }

    /// Mueve la envolvente. Dice la amplitud mientras sube y el nivel, en decibelios, en lo demás.
    fn envolver(&mut self) -> i32 {
        match self.fase {
            Fase::Sube => {
                self.nivel += self.subir;
                if self.nivel >= 0x3FF << LENTO {
                    self.nivel = 0x3FF << LENTO;
                    if self.r[5] & 0x4000 == 0 {
                        self.fase = if self.bajar[0] >= 1024 << LENTO {
                            Fase::Sostiene
                        } else {
                            Fase::Baja
                        };
                    }
                }
                if self.r[4] & 0x20 != 0 {
                    return 0x3FF << (FINO - 10);
                }
            }
            Fase::Baja => {
                self.nivel = (self.nivel - self.bajar[0]).max(0);
                if self.nivel >> (LENTO + 5) <= 31 - self.campo(5, 5, 31) {
                    self.fase = Fase::Sostiene;
                }
            }
            Fase::Sostiene => {
                if self.campo(4, 11, 31) != 0 {
                    self.nivel = (self.nivel - self.bajar[1]).max(0);
                }
            }
            Fase::Suelta => {
                self.nivel -= self.bajar[2];
                if self.nivel <= 0 {
                    self.nivel = 0;
                    self.parar();
                }
            }
        }
        (self.nivel >> LENTO) << (FINO - 10)
    }

    /// Cuánto multiplica un temblor: el del tono o el del volumen.
    fn temblar(&mut self, de_volumen: bool, azar: u32) -> i32 {
        let n = usize::from(de_volumen);
        let paso = TEMBLOR[self.campo(9, 10, 31) as usize] * 65_536.0 / RITMO as f32;
        self.tiembla[n] = self.tiembla[n].wrapping_add(paso as u16);
        let i = i32::from(self.tiembla[n] >> 8);
        let (onda, hondo) = if de_volumen {
            (self.campo(9, 3, 3), self.campo(9, 0, 7) as usize)
        } else {
            (self.campo(9, 8, 3), self.campo(9, 5, 7) as usize)
        };
        let v = match (onda, de_volumen) {
            (0, true) => 255 - i,
            (0, false) => i32::from(i as i8),
            (1, true) => {
                if i < 128 {
                    255
                } else {
                    0
                }
            }
            (1, false) => {
                if i < 128 {
                    127
                } else {
                    -128
                }
            }
            (2, true) => {
                if i < 128 {
                    255 - i * 2
                } else {
                    i * 2 - 256
                }
            }
            (2, false) => match i {
                0..64 => i * 2,
                64..128 => 255 - i * 2,
                128..192 => 256 - i * 2,
                _ => i * 2 - 511,
            },
            (_, true) => (azar & 0xFF) as i32,
            _ => 128 - (azar & 0xFF) as i32,
        } as f32;
        let f = if de_volumen {
            decibelios(-TEMBLOR_VOLUMEN[hondo] * v / 256.0)
        } else {
            2_f32.powf(TEMBLOR_TONO[hondo] * v / 128.0 / 1200.0)
        };
        (f * UNO as f32) as i32
    }

    /// Al llegar a los límites de la grabación: se acaba, vuelve al principio o da la vuelta.
    fn dar_la_vuelta(&mut self) {
        let (desde, hasta) = (u32::from(self.r[2]), u32::from(self.r[3]));
        for segunda in [false, true] {
            let va = if segunda { self.sigue } else { self.va };
            let donde = va >> FINO;
            let (fino_desde, fino_hasta) = (desde << FINO, hasta << FINO);
            let antes_del_principio = donde < desde || va & 0x8000_0000 != 0;
            let nueva = match self.campo(0, 5, 3) {
                0 => {
                    if donde >= desde && donde >= hasta {
                        self.parar();
                    }
                    continue;
                }
                1 if donde >= hasta => fino_desde.wrapping_add(va - fino_hasta),
                2 if donde >= desde && !self.atras => {
                    self.atras = true;
                    fino_hasta.wrapping_sub(va - fino_desde)
                }
                2 if self.atras && antes_del_principio => {
                    fino_hasta.wrapping_sub(fino_desde.wrapping_sub(va))
                }
                3 if donde >= hasta && va & 0x8000_0000 == 0 => {
                    self.atras = true;
                    fino_hasta.wrapping_sub(va - fino_hasta)
                }
                3 if self.atras && antes_del_principio => {
                    self.atras = false;
                    fino_desde.wrapping_add(fino_desde.wrapping_sub(va))
                }
                _ => continue,
            };
            if segunda {
                self.sigue = nueva;
            } else {
                self.va = nueva;
            }
        }
    }
}

/// El procesador de efectos: 128 pasos por muestra.
struct Efectos {
    pesos: [u16; 64],
    sitios: [u16; 32],
    programa: Vec<u16>,
    temporales: [i32; 128],
    leidos: [i32; 32],
    entran: [i32; 16],
    salen: [i16; 16],
    vuelta: u32,
    pasos: usize,
}

/// Un número de 24 bits en los 16 de la memoria: signo, exponente y lo demás.
fn encoger(v: i32) -> u16 {
    let signo = v >> 23 & 1;
    let ceros = ((v ^ v << 1) as u32 & 0xFF_FFFF) << 8;
    let exponente = ceros.leading_zeros().min(12) as i32;
    let v = if exponente < 12 {
        (v << exponente) & 0x3F_FFFF
    } else {
        v << 11
    };
    (v >> 11 & 0x7FF | signo << 15 | exponente << 11) as u16
}

fn estirar(v: u16) -> i32 {
    let (signo, exponente) = (i32::from(v >> 15), i32::from(v >> 11 & 15));
    let mut s = i32::from(v & 0x7FF) << 11 | signo << 23;
    s |= if exponente > 11 {
        signo << 22
    } else {
        (signo ^ 1) << 22
    };
    s << 8 >> 8 >> exponente.min(11)
}

fn de_24(v: i32) -> i32 {
    v << 8 >> 8
}

pub struct Scsp {
    pub ram: Vec<u8>,
    voces: [Voz; 32],
    r: [u16; 0x18],
    pila: [i16; 64],
    cima: usize,
    efectos: Efectos,
    /// Los tres relojes, con ocho bits de decimales.
    relojes: [u32; 3],
    mira: usize,
    azar: u32,
}

impl Scsp {
    pub fn nuevo() -> Self {
        Self {
            ram: vec![0; MEMORIA],
            voces: [Voz::default(); 32],
            r: [0; 0x18],
            pila: [0; 64],
            cima: 0,
            efectos: Efectos {
                pesos: [0; 64],
                sitios: [0; 32],
                programa: vec![0; 512],
                temporales: [0; 128],
                leidos: [0; 32],
                entran: [0; 16],
                salen: [0; 16],
                vuelta: 0,
                pasos: 0,
            },
            relojes: [0; 3],
            mira: 0,
            azar: 0x1234_5678,
        }
    }

    fn palabra(ram: &[u8], a: u32) -> i16 {
        let a = a as usize & (MEMORIA - 2);
        i16::from_be_bytes([ram[a], ram[a + 1]])
    }

    /// `a` cuenta desde el primer registro.
    pub fn leer(&self, a: u32) -> u16 {
        let a = a & 0xFFE;
        let i = a as usize / 2;
        let partida = |v: i32| {
            if a & 2 != 0 {
                v as u16
            } else {
                (v >> 16) as u16
            }
        };
        let e = &self.efectos;
        match a {
            0..0x400 => self.voces[i / 16].r[i % 16],
            // Las colas del MIDI, siempre vacías.
            0x404 => 0x900,
            0x408 => {
                let v = &self.voces[self.mira];
                let nivel = (0x1F - (v.nivel >> (LENTO + 5))) & 0x1F;
                ((v.va >> (FINO + 12) & 15) << 7 | (v.fase as u32) << 5) as u16 | nivel as u16
            }
            0x400..0x430 => self.r[i & 0x1F],
            0x600..0x680 => self.pila[i & 63] as u16,
            0x700..0x780 => e.pesos[i & 63],
            0x780..0x800 => e.sitios[i & 31],
            0x800..0xC00 => e.programa[i & 511],
            0xC00..0xE00 => partida(e.temporales[(i / 2) & 127]),
            0xE00..0xE80 => partida(e.leidos[(i / 2) & 31]),
            0xE80..0xEC0 => partida(e.entran[(i / 2) & 15]),
            0xEC0..0xEE0 => e.salen[i & 15] as u16,
            _ => 0,
        }
    }

    pub fn escribir(&mut self, a: u32, v: u16) {
        let a = a & 0xFFE;
        let i = a as usize / 2;
        match a {
            0..0x400 => {
                let (n, r) = (i / 16, i % 16);
                self.voces[n].r[r] = v;
                match r {
                    0 if v & 0x1000 != 0 => {
                        self.voces[n].r[0] &= !0x1000;
                        for v in &mut self.voces {
                            if v.r[0] & 0x800 == 0 {
                                v.fase = Fase::Suelta;
                            } else if v.fase == Fase::Suelta {
                                v.empezar();
                            }
                        }
                    }
                    5 => {
                        let v = &mut self.voces[n];
                        v.bajar[2] = TABLAS.bajar[v.campo(5, 0, 31) as usize * 2];
                    }
                    8 => self.voces[n].poner_paso(),
                    _ => {}
                }
            }
            0x400..0x430 => self.de_todos(i & 0x1F, v),
            0x600..0x680 => self.pila[i & 63] = v as i16,
            0x700..0x780 => self.efectos.pesos[i & 63] = v,
            0x780..0x7C0 => self.efectos.sitios[i & 31] = v,
            0x800..0xC00 => {
                let e = &mut self.efectos;
                e.programa[i & 511] = v;
                let ultimo = e.programa.iter().rposition(|p| *p != 0);
                e.pasos = ultimo.map_or(0, |u| u / 4 + 1);
            }
            _ => {}
        }
    }

    fn de_todos(&mut self, r: usize, v: u16) {
        match r {
            0x04 => self.mira = usize::from(v >> 11),
            // Un aviso solo se puede pedir a mano; los demás llegan.
            0x10 => self.r[r] |= v & 0x20,
            0x11 => self.r[0x10] &= !v,
            _ => self.r[r] = v,
        }
        match r {
            0x0B if v & 0x1000 != 0 => self.mover(),
            0x0C..=0x0E => self.relojes[r - 0x0C] = u32::from(v & 0xFF) << 8,
            _ => {}
        }
    }

    /// Mueve un trozo entre la memoria y los registros.
    fn mover(&mut self) {
        let [bajo, medio, alto] = [self.r[9], self.r[10], self.r[11]];
        let mut m = u32::from(medio & 0xF000) << 4 | u32::from(bajo & 0xFFFE);
        let mut r = u32::from(medio & 0xFFE);
        let (a_memoria, ceros) = (alto & 0x2000 != 0, alto & 0x4000 != 0);
        for _ in 0..(alto & 0xFFE) / 2 {
            let i = m as usize & (MEMORIA - 2);
            if a_memoria {
                let v = if ceros { 0 } else { self.leer(r) };
                self.ram[i..i + 2].copy_from_slice(&v.to_be_bytes());
            } else if r != 0x416 {
                // Lo que manda en esto no puede cambiar a medias.
                let v = if ceros {
                    0
                } else {
                    Self::palabra(&self.ram, m) as u16
                };
                self.escribir(r, v);
            }
            (m, r) = (m + 2, r + 2);
        }
        self.r[11] = alto & !0x1000;
        self.r[0x10] |= 0x10;
    }

    /// El aviso más importante de los que esperan, si hay alguno.
    pub fn aviso(&self) -> u8 {
        let hay = self.r[0x10] & self.r[0x0F];
        if hay == 0 {
            return 0;
        }
        (0..11)
            .filter(|n| hay >> n & 1 != 0)
            .map(|n: u32| {
                let n = n.min(7);
                (0..3).fold(0, |v, i| v | (self.r[0x12 + i] >> n & 1) << i) as u8
            })
            .max()
            .unwrap_or(0)
    }

    /// Una muestra.
    pub fn paso(&mut self) -> [i16; 2] {
        for n in 0..3 {
            self.relojes[n] += 256 >> (self.r[0x0C + n] >> 8 & 7);
            if self.relojes[n] >= 0xFF00 {
                self.relojes[n] = 0;
                self.r[0x10] |= 0x40 << n;
            }
        }
        self.r[0x10] |= 0x400;
        let lados = &TABLAS.lados;
        let mut suma = [0_i64; 2];
        let mut mezcla = |v: i32, como: usize| {
            for l in 0..2 {
                suma[l] += (i64::from(v) * i64::from(lados[como][l])) >> FINO;
            }
        };
        for n in 0..32 {
            if self.voces[n].suena {
                let v = self.voz(n);
                let x = &self.voces[n];
                let volumen = if x.r[6] & 0x100 != 0 {
                    0
                } else {
                    usize::from(x.r[6] & 0xFF)
                };
                let entra = lados[volumen | usize::from(x.r[10] & 7) << 13][0];
                let a = usize::from(x.r[10] >> 3 & 15);
                let entra = (i64::from(v) * i64::from(entra)) >> (FINO - 2);
                self.efectos.entran[a] = self.efectos.entran[a].wrapping_add(entra as i32);
                mezcla(v, volumen | usize::from(x.r[11] & 0xFF00));
            }
            self.cima = (self.cima + 1) & 63;
        }
        self.dar_efectos();
        for n in 0..16 {
            let r = usize::from(self.voces[n].r[11]);
            if r & 0xE0 != 0 {
                mezcla(
                    self.efectos.salen[n].into(),
                    (r & 0x1F) << 8 | (r & 0xE0) << 8,
                );
            }
        }
        let volumen = i64::from(self.r[0] & 15);
        suma.map(|v| ((v >> 2).clamp(-32_768, 32_767) * volumen / 15) as i16)
    }

    fn voz(&mut self, n: usize) -> i32 {
        self.azar ^= self.azar << 13;
        self.azar ^= self.azar >> 17;
        self.azar ^= self.azar << 5;
        let azar = self.azar;
        let v = &mut self.voces[n];
        let mut paso = v.paso;
        if v.r[9] & 0xE0 != 0 {
            let f = v.temblar(false, azar);
            paso = ((u64::from(paso) * f as u64) >> FINO) as u32;
        }
        let ocho = v.r[0] & 0x10 != 0;
        let mut donde = [v.va, v.sigue].map(|a| {
            if ocho {
                a >> FINO
            } else {
                a >> (FINO - 1) & !1
            }
        });
        if v.r[7] != 0 {
            let de = |n: i32| i32::from(self.pila[(self.cima + n as usize) & 63]);
            let m = (de(v.campo(7, 6, 63)) + de(v.campo(7, 0, 63))) / 2;
            let m = (m << 10) >> (0x1A - v.campo(7, 12, 15));
            let m = if ocho { m } else { m << 1 };
            donde = donde.map(|a| a.wrapping_add(m as u32));
        }
        let base = u32::from(v.r[0] & 15) << 16 | u32::from(v.r[1]);
        let mut s = match v.campo(0, 7, 3) {
            0 => {
                let [a, b] = donde.map(|d| {
                    let a = base.wrapping_add(d);
                    if ocho {
                        i32::from(self.ram[a as usize & (MEMORIA - 1)] as i8) << 8
                    } else {
                        Self::palabra(&self.ram, a).into()
                    }
                });
                let f = v.va as i32 & (UNO - 1);
                (a * (UNO - f) + b * f) >> FINO
            }
            1 => i32::from(azar as i16),
            _ => 0,
        };
        if v.r[0] & 0x200 != 0 {
            s ^= 0x7FFF;
        }
        if v.r[0] & 0x400 != 0 {
            s = i32::from((s ^ 0x8000) as i16);
        }
        v.va = if v.atras {
            v.va.wrapping_sub(paso)
        } else {
            v.va.wrapping_add(paso)
        };
        v.sigue = v.va.wrapping_add(1 << FINO);
        let al_principio = v.va >> FINO >= u32::from(v.r[2]) && !v.atras;
        if al_principio && v.r[5] & 0x4000 != 0 && v.fase == Fase::Sube {
            v.fase = Fase::Baja;
        }
        v.dar_la_vuelta();
        // Sin envolvente ni volumen, si va directa.
        let directa = v.r[6] & 0x100 != 0;
        if !directa {
            if v.r[9] & 7 != 0 {
                s = (s * v.temblar(true, azar)) >> FINO;
            }
            let sube = v.fase == Fase::Sube;
            let e = v.envolver();
            let e = if sube {
                e
            } else {
                TABLAS.amplitud[(e >> (FINO - 10)) as usize & 0x3FF]
            };
            s = (s * e) >> FINO;
        }
        if v.r[6] & 0x200 == 0 {
            let volumen = if directa {
                0
            } else {
                usize::from(v.r[6] & 0xFF)
            };
            let como = volumen | 7 << 13;
            let p = i64::from(s) * i64::from(TABLAS.lados[como][0]);
            self.pila[self.cima] = (p >> (FINO + 1)) as i16;
        }
        s
    }

    fn dar_efectos(&mut self) {
        let e = &mut self.efectos;
        if e.pasos == 0 {
            e.entran = [0; 16];
            return;
        }
        let donde = u32::from(self.r[1] & 0x3F) << 12;
        let gira = (0x2000_u32 << (self.r[1] >> 7 & 3)) - 1;
        let mut salen = [0_i32; 16];
        let (mut acumula, mut de_memoria) = (0_i32, 0);
        let (mut fraccion, mut y_guardada, mut mas) = (0, 0, 0_u32);
        for paso in 0..e.pasos {
            let p: [u32; 4] = std::array::from_fn(|i| e.programa[paso * 4 + i].into());
            let bit = |i: usize, b: u32| p[i] >> b & 1 != 0;
            let viejo = de_24(e.temporales[(p[0] >> 8).wrapping_add(e.vuelta) as usize & 127]);
            let cual = (p[1] >> 6 & 63) as usize;
            let mut entra = de_24(match cual {
                0..32 => e.leidos[cual],
                32..48 => e.entran[cual - 32] << 4,
                _ => 0,
            });
            if bit(1, 5) {
                let a = (p[1] & 31) as usize;
                e.leidos[a] = de_memoria;
                if a == cual {
                    entra = de_memoria;
                }
            }
            let suma = match (bit(2, 1), bit(2, 0)) {
                (true, _) => 0,
                (_, true) => acumula,
                _ => viejo,
            };
            let suma = if bit(2, 2) { suma.wrapping_neg() } else { suma };
            let x = if bit(1, 15) { entra } else { viejo };
            let y = match p[1] >> 13 & 3 {
                0 => fraccion,
                1 => i32::from(e.pesos[(p[3] >> 9 & 63) as usize]) >> 3,
                2 => y_guardada >> 11 & 0x1FFF,
                _ => y_guardada >> 4 & 0xFFF,
            };
            if bit(2, 3) {
                y_guardada = entra;
            }
            let mueve = p[2] >> 4 & 3;
            let tope = |v: i32| v.clamp(-0x80_0000, 0x7F_FFFF);
            let movido = match mueve {
                0 => tope(acumula),
                1 => tope(acumula.wrapping_mul(2)),
                2 => de_24(acumula.wrapping_mul(2)),
                _ => de_24(acumula),
            };
            let y = y << 19 >> 19;
            acumula = (((i64::from(x) * i64::from(y)) >> 12) as i32).wrapping_add(suma);
            if bit(0, 7) {
                e.temporales[(p[0] & 127).wrapping_add(e.vuelta) as usize & 127] = movido;
            }
            if bit(2, 6) {
                fraccion = if mueve == 3 {
                    movido & 0xFFF
                } else {
                    movido >> 11 & 0x1FFF
                };
            }
            // La memoria solo se toca en los pasos impares.
            if paso & 1 != 0 && p[2] & 0x6000 != 0 {
                let mut a = u32::from(e.sitios[(p[3] >> 2 & 31) as usize]);
                if bit(3, 1) {
                    a = a.wrapping_add(mas & 0xFFF);
                }
                a = a.wrapping_add(p[3] & 1);
                a = if bit(2, 15) {
                    a & 0xFFFF
                } else {
                    a.wrapping_add(e.vuelta) & gira
                };
                let a = a.wrapping_add(donde) << 1;
                let entero = bit(3, 15);
                if bit(2, 13) {
                    let v = Self::palabra(&self.ram, a);
                    de_memoria = if entero {
                        i32::from(v) << 8
                    } else {
                        estirar(v as u16)
                    };
                }
                if bit(2, 14) {
                    let v = if entero {
                        (movido >> 8) as u16
                    } else {
                        encoger(movido)
                    };
                    let a = a as usize & (MEMORIA - 2);
                    self.ram[a..a + 2].copy_from_slice(&v.to_be_bytes());
                }
            }
            if bit(2, 7) {
                mas = if mueve == 3 {
                    movido >> 12 & 0xFFF
                } else {
                    entra >> 16
                } as u32;
            }
            if bit(2, 12) {
                let a = (p[2] >> 8 & 15) as usize;
                salen[a] = salen[a].wrapping_add(movido >> 8);
            }
        }
        e.vuelta = e.vuelta.wrapping_sub(1);
        e.entran = [0; 16];
        e.salen = salen.map(|v| v as i16);
    }
}
