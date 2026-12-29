//! El chip de sonido de la PlayStation: veinticuatro voces grabadas y su sala de ecos. Escrito desde la documentación
//! pública de la consola.

use std::sync::LazyLock;

const MEMORIA: usize = 512 << 10;

/// Los pesos con que mezcla cuatro muestras seguidas, según lo que falte para la siguiente. Una campana, como la de la
/// consola, hecha con su fórmula.
static CAMPANA: LazyLock<[[i32; 4]; 256]> = LazyLock::new(|| {
    use std::f64::consts::PI;
    let alto = |n: usize| {
        let k = 0.5 + n as f64;
        let ventana = 1.0
            + ((PI * k * 2.0 / 1023.0).cos() - 1.0) * 0.5
            + ((PI * k * 4.0 / 1023.0).cos() - 1.0) * 0.08;
        (PI * k * 1.28 / 1024.0).sin() * ventana / k
    };
    std::array::from_fn(|i| {
        let p = [alto(256 + i), alto(i), alto(255 - i), alto(511 - i)];
        let suma: f64 = p.iter().sum();
        p.map(|v| (v / suma * 32_768.0).round() as i32)
    })
});

#[derive(Clone, Copy, Default, PartialEq)]
enum Fase {
    #[default]
    Callada,
    Sube,
    Baja,
    Sostiene,
    Suelta,
}

#[derive(Clone, Copy, Default)]
struct Voz {
    /// Sus ocho registros, tal como se escriben.
    r: [u16; 8],
    fase: Fase,
    /// De la envolvente: dónde está y lo que falta para moverse.
    nivel: i32,
    espera: u32,
    /// Por dónde va en la memoria, en bytes.
    donde: usize,
    vuelve: usize,
    /// Doce bits de decimales.
    cuenta: u32,
    bloque: [i16; 28],
    antes: [i16; 3],
    previas: [i32; 2],
    sale: i32,
    acabo: bool,
}

pub struct Spu {
    voces: [Voz; 24],
    pub ram: Vec<u8>,
    r: [u16; 0x100],
    /// Dónde se está escribiendo.
    aguja: usize,
    ruido: u32,
    cuenta_ruido: i32,
    /// La sala: por dónde va su memoria, y si toca un lado o el otro.
    sala: usize,
    impar: bool,
    eco: [i32; 2],
    entra: [i32; 2],
}

fn volumen(r: u16) -> i32 {
    // Los que se mueven solos se dan por llegados.
    if r & 0x8000 != 0 {
        return if r & 0x2000 != 0 { 0 } else { 0x3FFF };
    }
    i32::from((r << 1) as i16) >> 1
}

impl Spu {
    pub fn nuevo() -> Self {
        Self {
            voces: [Voz::default(); 24],
            ram: vec![0; MEMORIA],
            r: [0; 0x100],
            aguja: 0,
            ruido: 1,
            cuenta_ruido: 0,
            sala: 0,
            impar: false,
            eco: [0; 2],
            entra: [0; 2],
        }
    }

    /// `a` cuenta en bytes desde el primer registro.
    pub fn leer(&self, a: usize) -> u16 {
        let i = a / 2;
        match a {
            0..0x180 if a & 15 == 12 => self.voces[a / 16].nivel as u16,
            0x1AE => self.r[0xD5] & 0x3F | (self.r[0xD5] & 0x20) << 2,
            0x19C | 0x19E => {
                let desde = if a == 0x19C { 0 } else { 16 };
                self.voces[desde..]
                    .iter()
                    .take(16)
                    .enumerate()
                    .fold(0, |s, (n, v)| s | u16::from(v.acabo) << n)
            }
            0..0x180 => self.voces[a / 16].r[i & 7],
            _ => self.r[i & 0xFF],
        }
    }

    pub fn escribir(&mut self, a: usize, v: u16) {
        let i = (a / 2) & 0xFF;
        if a < 0x180 {
            let voz = &mut self.voces[a / 16];
            voz.r[i & 7] = v;
            match i & 7 {
                6 => voz.nivel = i32::from(v as i16),
                7 => voz.vuelve = usize::from(v) * 8,
                _ => {}
            }
            return;
        }
        self.r[i] = v;
        match a {
            0x188 | 0x18A => self.pulsar(v, usize::from(a == 0x18A) * 16),
            0x18C | 0x18E => {
                for (n, voz) in self.voces[usize::from(a == 0x18E) * 16..]
                    .iter_mut()
                    .take(16)
                    .enumerate()
                {
                    if v >> n & 1 != 0 && voz.fase != Fase::Callada {
                        (voz.fase, voz.espera) = (Fase::Suelta, 0);
                    }
                }
            }
            0x1A2 => self.sala = usize::from(v) * 8,
            0x1A6 => self.aguja = usize::from(v) * 8,
            0x1A8 => self.guardar(v),
            _ => {}
        }
    }

    fn pulsar(&mut self, v: u16, desde: usize) {
        for (n, voz) in self.voces[desde..].iter_mut().take(16).enumerate() {
            if v >> n & 1 == 0 {
                continue;
            }
            *voz = Voz {
                r: voz.r,
                fase: Fase::Sube,
                donde: usize::from(voz.r[3]) * 8,
                vuelve: usize::from(voz.r[7]) * 8,
                // Con el bloque gastado, lo primero es leer otro.
                cuenta: 28 << 12,
                ..Voz::default()
            };
        }
    }

    /// Dos bytes en la memoria de sonido, y la aguja avanza.
    pub fn guardar(&mut self, v: u16) {
        let i = self.aguja & (MEMORIA - 2);
        self.ram[i..i + 2].copy_from_slice(&v.to_le_bytes());
        self.aguja = (i + 2) % MEMORIA;
    }

    pub fn sacar(&mut self) -> u16 {
        let i = self.aguja & (MEMORIA - 2);
        self.aguja = (i + 2) % MEMORIA;
        u16::from_le_bytes([self.ram[i], self.ram[i + 1]])
    }

    fn doble(&self, a: usize) -> u32 {
        u32::from(self.r[a / 2]) | u32::from(self.r[a / 2 + 1]) << 16
    }

    /// Una muestra.
    pub fn paso(&mut self) -> [i16; 2] {
        let control = self.r[0xD5];
        let (con_ruido, con_eco, empujadas) =
            (self.doble(0x194), self.doble(0x198), self.doble(0x190));
        self.hacer_ruido(control);
        let ruido = i32::from(self.ruido as u16 as i16);
        let (mut seco, mut a_la_sala) = ([0; 2], [0; 2]);
        let mut anterior = 0;
        for n in 0..24 {
            let v = &mut self.voces[n];
            if v.fase == Fase::Callada {
                anterior = 0;
                v.sale = 0;
                continue;
            }
            let mut paso = u32::from(v.r[2]);
            if n > 0 && empujadas >> n & 1 != 0 {
                paso = ((i64::from(paso as u16 as i16) * i64::from(anterior + 0x8000)) >> 15)
                    as u32
                    & 0xFFFF;
            }
            while v.cuenta >= 28 << 12 {
                v.cuenta -= 28 << 12;
                v.otro_bloque(&self.ram);
            }
            let mut m = if con_ruido >> n & 1 != 0 {
                ruido
            } else {
                v.mezclada()
            };
            v.cuenta += paso.min(0x4000);
            m = (m * v.nivel) >> 15;
            v.envolver();
            (v.sale, anterior) = (m, m);
            for lado in 0..2 {
                let s = (m * volumen(v.r[lado])) >> 14;
                seco[lado] += s;
                if con_eco >> n & 1 != 0 {
                    a_la_sala[lado] += s;
                }
            }
        }
        // La sala va a la mitad: cada muestra, un lado.
        self.entra = [0, 1].map(|l| self.entra[l] + a_la_sala[l]);
        self.impar = !self.impar;
        if !self.impar {
            let entra = self.entra.map(|v| (v / 2).clamp(-32_768, 32_767));
            self.entra = [0; 2];
            self.eco = self.sonar_sala(entra, control & 0x80 != 0);
        }
        if control & 0x4000 == 0 || control & 0x8000 == 0 {
            return [0; 2];
        }
        [0, 1].map(|l| {
            let eco = (self.eco[l] * i32::from(self.r[0xC2 + l] as i16)) >> 15;
            let v = ((seco[l] + eco).clamp(-32_768, 32_767) * volumen(self.r[0xC0 + l])) >> 14;
            v.clamp(-32_768, 32_767) as i16
        })
    }

    fn hacer_ruido(&mut self, control: u16) {
        let (mueve, paso) = (control >> 10 & 15, i32::from(control >> 8 & 3) + 4);
        self.cuenta_ruido -= paso;
        if self.cuenta_ruido < 0 {
            let r = self.ruido;
            let bit = (r >> 15 ^ r >> 12 ^ r >> 11 ^ r >> 10 ^ 1) & 1;
            self.ruido = r << 1 | bit;
            let cada = 0x2_0000 >> mueve;
            while self.cuenta_ruido < 0 {
                self.cuenta_ruido += cada;
            }
        }
    }

    /// La sala de ecos: paredes que devuelven el sonido y dos pasillos. Trabaja en la parte alta de la memoria.
    fn sonar_sala(&mut self, entra: [i32; 2], escribe: bool) -> [i32; 2] {
        let base = usize::from(self.r[0xD1]) * 8;
        if base >= MEMORIA {
            return [0; 2];
        }
        let mide = MEMORIA - base;
        if self.sala < base {
            self.sala = base;
        }
        let r = |i: usize| i32::from(self.r[0xE0 + i] as i16);
        let sitio = |i: usize, menos: usize| {
            let d = usize::from(self.r[0xE0 + i]) * 8;
            (base + (self.sala - base + (d + mide * 2).saturating_sub(menos)) % mide) & !1
        };
        let ram = &self.ram;
        let ver = |a: usize| i32::from(i16::from_le_bytes([ram[a], ram[a + 1]]));
        let por = |a: i32, b: i32| (a * b) >> 15;
        let corta = |v: i32| v.clamp(-32_768, 32_767);
        let (pared, vuelta) = (r(2), r(7));
        let mut apunta = Vec::with_capacity(8);
        let mut sale = [0; 2];
        for l in 0..2 {
            let e = por(entra[l], r(30 + l));
            // Las dos paredes de cada lado: la suya y la de enfrente.
            for (a, de) in [(10 + l, 16 + l), (18 + l, 25 - l)] {
                let antes = ver(sitio(a, 2));
                let v = corta(e + por(ver(sitio(de, 0)), vuelta) - antes);
                apunta.push((sitio(a, 0), corta(por(v, pared) + antes)));
            }
            let mut s = corta(
                por(ver(sitio(12 + l, 0)), r(3))
                    + por(ver(sitio(14 + l, 0)), r(4))
                    + por(ver(sitio(20 + l, 0)), r(5))
                    + por(ver(sitio(22 + l, 0)), r(6)),
            );
            for (pasillo, (a, cuanto)) in [(26 + l, r(8)), (28 + l, r(9))].into_iter().enumerate() {
                let atras = usize::from(self.r[0xE0 + pasillo]) * 8;
                let viejo = ver(sitio(a, atras));
                let v = corta(s - por(viejo, cuanto));
                apunta.push((sitio(a, 0), v));
                s = corta(por(v, cuanto) + viejo);
            }
            sale[l] = s;
        }
        if escribe {
            for (a, v) in apunta {
                self.ram[a..a + 2].copy_from_slice(&(v as i16).to_le_bytes());
            }
        }
        self.sala += 2;
        if self.sala >= MEMORIA {
            self.sala = base;
        }
        sale
    }
}

impl Voz {
    /// Dieciséis bytes: cómo se predice, qué pasa al acabar y 28 muestras de cuatro bits.
    fn otro_bloque(&mut self, ram: &[u8]) {
        const PESOS: [[i32; 2]; 5] = [[0, 0], [60, 0], [115, -52], [98, -55], [122, -60]];
        self.antes = [self.bloque[25], self.bloque[26], self.bloque[27]];
        let i = self.donde & (MEMORIA - 16);
        let b = &ram[i..i + 16];
        let (mueve, cual, marcas) = (b[0] & 15, usize::from(b[0] >> 4).min(4), b[1]);
        let mueve = if mueve > 12 { 9 } else { mueve };
        for (n, s) in self.bloque.iter_mut().enumerate() {
            let medio = b[2 + n / 2] >> (4 * (n & 1)) & 15;
            let v = i32::from((u16::from(medio) << 12) as i16) >> mueve;
            let [a, c] = self.previas;
            let v = v + ((a * PESOS[cual][0] + c * PESOS[cual][1] + 32) >> 6);
            let v = v.clamp(-32_768, 32_767);
            self.previas = [v, a];
            *s = v as i16;
        }
        if marcas & 4 != 0 {
            self.vuelve = i;
        }
        if marcas & 1 != 0 {
            self.acabo = true;
            self.donde = self.vuelve;
            if marcas & 2 == 0 {
                (self.fase, self.nivel) = (Fase::Callada, 0);
            }
        } else {
            self.donde = (i + 16) % MEMORIA;
        }
    }

    fn mezclada(&self) -> i32 {
        let i = (self.cuenta >> 12) as usize;
        let p = &CAMPANA[(self.cuenta >> 4 & 0xFF) as usize];
        let en = |k: usize| {
            // Las tres de antes son del bloque anterior.
            let n = i + k;
            i32::from(if n < 3 {
                self.antes[n]
            } else {
                self.bloque[n - 3]
            })
        };
        (0..4).map(|k| (en(k) * p[k]) >> 15).sum()
    }

    fn envolver(&mut self) {
        let (bajo, alto) = (u32::from(self.r[4]), u32::from(self.r[5]));
        let sostenido = ((bajo as i32 & 15) + 1) * 0x800;
        // Cuánto tarda, si se curva y si baja.
        let (ritmo, curva, baja) = match self.fase {
            Fase::Callada => return,
            Fase::Sube => (bajo >> 8 & 0x7F, bajo & 0x8000 != 0, false),
            Fase::Baja => ((bajo >> 4 & 15) << 2, true, true),
            Fase::Sostiene => (alto >> 6 & 0x7F, alto & 0x8000 != 0, alto & 0x4000 != 0),
            Fase::Suelta => ((alto & 31) << 2, alto & 0x20 != 0, true),
        };
        if self.espera > 0 {
            self.espera -= 1;
            if self.espera > 0 {
                return;
            }
        }
        let (mueve, paso) = (ritmo as i32 >> 2, ritmo as i32 & 3);
        let mut cada = 1_u32 << (mueve - 11).max(0);
        let mut mas = if baja { -8 + paso } else { 7 - paso } << (11 - mueve).max(0);
        if curva && baja {
            mas = (mas * self.nivel) >> 15;
        } else if curva && self.nivel > 0x6000 {
            cada *= 4;
        }
        self.espera = cada;
        self.nivel = (self.nivel + mas).clamp(0, 0x7FFF);
        match self.fase {
            Fase::Sube if self.nivel >= 0x7FFF => (self.fase, self.espera) = (Fase::Baja, 0),
            Fase::Baja if self.nivel <= sostenido => (self.fase, self.espera) = (Fase::Sostiene, 0),
            Fase::Suelta if self.nivel == 0 => self.fase = Fase::Callada,
            _ => {}
        }
    }
}
