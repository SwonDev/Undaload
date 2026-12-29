//! Música de Nintendo DS con el programa del juego (2SF): sus dos procesadores, lo que se dicen entre ellos, el
//! cartucho y el sonido. Sin imagen, sin mandos y sin red. Las rutinas del sistema están escritas de nuevo, desde la
//! documentación pública de la consola.

use std::collections::VecDeque;

use crate::arm::{AVISO, Arm, Memoria, SISTEMA, SUPERVISOR};
use crate::bytes::{le32, trozo};
use crate::nds::{self, Clase, RITMO, Voz, mezclar};
use crate::portatil::{self, Trozos as _};
use crate::{Falla, Maquina, Res};

/// Lo que da el reloj de la consola en un segundo, y en una línea de la pantalla.
const RELOJ: u32 = 33_513_982;
const LINEA: u32 = 2130;
const LINEAS: u16 = 263;
const PANTALLA: u16 = 192;
/// Cada procesador corre este rato, y luego el otro.
const TURNO: i32 = 64;
const PRINCIPAL: usize = 4 << 20;
const COMPARTIDA: usize = 32 << 10;
const MAX_CARTUCHO: usize = 256 << 20;
const COLA: usize = 16;

// Los avisos, por su bit.
const DE_PANTALLA: u32 = 0;
const DE_SEGUIR: u32 = 16;
const DE_VACIA: u32 = 17;
const DE_CARTA: u32 = 18;
const DE_CARTUCHO: u32 = 19;
const DE_SERIE: u32 = 23;

/// Lo que hace el sistema con un aviso: guarda lo suyo, llama a quien diga el juego y vuelve. En el procesador de los
/// juegos hay que preguntar antes dónde está su memoria rápida.
const RUTINA_9: [u32; 9] = [
    0xE92D_500F,
    0xEE19_0F11,
    0xE1A0_0620,
    0xE1A0_0600,
    0xE280_0901,
    0xE28F_E000,
    0xE510_F004,
    0xE8BD_500F,
    0xE25E_F004,
];
const RUTINA_7: [u32; 6] = [
    0xE92D_500F,
    0xE3A0_0404,
    0xE28F_E000,
    0xE510_F004,
    0xE8BD_500F,
    0xE25E_F004,
];

#[derive(Clone, Copy, Default)]
struct Contador {
    vuelve: u16,
    modo: u16,
    cuenta: u32,
    resto: u32,
}

/// Lo que cada procesador tiene para él.
#[derive(Default)]
struct Suyo {
    relojes: [Contador; 4],
    /// Por dónde va cada mudanza de memoria: se fija al ponerla en marcha, y el registro no se mueve.
    mudanzas: [(u32, u32); 4],
    pide: u32,
    hay: u32,
    atiende: bool,
    /// Lo que le ha mandado el otro, y lo último que leyó.
    cartas: VecDeque<u32>,
    ultima: u32,
    /// Cómo quiere sus cartas: si se le avisa, y si las tiene puestas.
    correo: u16,
    dice: u16,
    pantalla: u16,
    parar: bool,
    vueltas: u32,
}

struct Placa {
    principal: Vec<u8>,
    compartida: Vec<u8>,
    /// Del de los juegos: sus dos memorias rápidas y dónde las tiene.
    instrucciones: Vec<u8>,
    datos: Vec<u8>,
    datos_en: u32,
    /// Del otro.
    propia: Vec<u8>,
    imagen: Vec<u8>,
    sistema: [[u8; 0x40]; 2],
    r: [Vec<u8>; 2],
    suyo: [Suyo; 2],
    reparto: u8,
    cartucho: Vec<u8>,
    orden: [u8; 8],
    /// Lo que falta por leer del cartucho: desde dónde y cuánto.
    lectura: (u32, u32),
    linea: u16,
    en_linea: u32,
    voces: [Voz; 16],
}

/// La memoria tal como la ve uno de los dos.
struct Vista<'a> {
    p: &'a mut Placa,
    /// 0, el de los juegos; 1, el del sonido.
    yo: usize,
}

fn corto(b: &[u8], a: usize) -> u16 {
    b.get(a..a + 2)
        .map_or(0, |t| u16::from_le_bytes([t[0], t[1]]))
}

impl Placa {
    fn avisar(&mut self, a: usize, cual: u32) {
        self.suyo[a].hay |= 1 << cual;
    }

    /// Lo que hay en una dirección que no es de los chips.
    fn donde(&self, yo: usize, a: u32) -> Option<(&[u8], usize)> {
        let i = a as usize;
        if yo == 0 {
            if a < 0x0200_0000 {
                return Some((&self.instrucciones, i & 0x7FFF));
            }
            if a.wrapping_sub(self.datos_en) < 0x4000 {
                return Some((&self.datos, i & 0x3FFF));
            }
        }
        Some(match a >> 24 {
            0 => (&self.sistema[1], i),
            2 => (&self.principal, i & (PRINCIPAL - 1)),
            3 => {
                if let Some(i) = self.en_compartida(yo, a) {
                    (&self.compartida, i)
                } else if yo == 1 {
                    (&self.propia, i & 0xFFFF)
                } else {
                    return None;
                }
            }
            5..=7 => (&self.imagen, i & 0xF_FFFF),
            0xFF => (&self.sistema[0], i & 0xFFFF),
            _ => return None,
        })
    }

    /// La memoria que se reparten entre los dos: toda para uno, o media para cada uno.
    fn en_compartida(&self, yo: usize, a: u32) -> Option<usize> {
        if yo == 1 && a >= 0x0380_0000 {
            return None;
        }
        let i = a as usize;
        let media = i & 0x3FFF;
        match (self.reparto & 3, yo) {
            (0, 0) | (3, 1) => Some(i & (COMPARTIDA - 1)),
            (1, 0) | (2, 1) => Some(media | 0x4000),
            (2, 0) | (1, 1) => Some(media),
            _ => None,
        }
    }

    fn guardar(&mut self, yo: usize, a: u32, v: &[u8]) {
        let i = a as usize;
        let n = v.len();
        let (m, i) = if yo == 0 && a < 0x0200_0000 {
            (&mut self.instrucciones, i & 0x7FFF)
        } else if yo == 0 && a.wrapping_sub(self.datos_en) < 0x4000 {
            (&mut self.datos, i & 0x3FFF)
        } else {
            match a >> 24 {
                2 => (&mut self.principal, i & (PRINCIPAL - 1)),
                3 => match self.en_compartida(yo, a) {
                    Some(i) => (&mut self.compartida, i),
                    None if yo == 1 => (&mut self.propia, i & 0xFFFF),
                    None => return,
                },
                5..=7 => (&mut self.imagen, i & 0xF_FFFF),
                _ => return,
            }
        };
        // Todo va en su sitio, así que un dato no se sale por el borde.
        if let Some(d) = m.get_mut(i..i + n) {
            d.copy_from_slice(v);
        }
    }

    fn leer_chip(&mut self, yo: usize, a: u32) -> u32 {
        let i = (a & 0xFF_FFFC) as usize;
        let s = &self.suyo[yo];
        let r = |i: usize| le32(&self.r[yo], i).unwrap_or(0);
        match i {
            0x04 => {
                let quieta = self.linea >= PANTALLA && self.linea < LINEAS - 1;
                let entre = self.en_linea > 1600;
                let igual = self.linea == s.pantalla >> 8 | (s.pantalla & 0x80) << 1;
                let marcas = u16::from(quieta) | u16::from(entre) << 1 | u16::from(igual) << 2;
                u32::from(s.pantalla & 0xFFF8 | marcas) | u32::from(self.linea) << 16
            }
            0x100..0x110 => {
                let t = &s.relojes[(i / 4) & 3];
                t.cuenta & 0xFFFF | u32::from(t.modo) << 16
            }
            0x130 => 0x03FF,
            0x134 => 0x007F_0000,
            0x180 => u32::from(self.suyo[1 - yo].dice >> 8 & 15 | s.dice & 0x4F00),
            0x184 => {
                let mias = &s.cartas;
                let suyas = &self.suyo[1 - yo].cartas;
                let marcas = u16::from(suyas.is_empty())
                    | u16::from(suyas.len() >= COLA) << 1
                    | u16::from(mias.is_empty()) << 8
                    | u16::from(mias.len() >= COLA) << 9;
                u32::from(s.correo & 0xC404 | marcas)
            }
            // El cartucho siempre tiene lista la palabra siguiente.
            0x1A4 => r(i) & 0x7F7F_FFFF | (u32::from(self.lectura.1 > 0) * 0x8080_0000),
            0x1C0 => r(i) & 0xFF7F,
            0x208 => s.atiende.into(),
            0x210 => s.pide,
            0x214 => s.hay,
            0x240 if yo == 1 => u32::from(self.reparto) << 8,
            0x280 | 0x2B0 => r(i) & 0x7FFF,
            0x300 => 1,
            // La tarjeta gráfica, siempre ociosa.
            0x600 => 0x0600_0000,
            0x400..0x500 if yo == 1 => {
                let v = &self.voces[(i / 16) & 15];
                if i & 12 == 0 {
                    r(i) & 0x7FFF_FFFF | u32::from(v.suena) << 31
                } else {
                    0
                }
            }
            0x10_0000 => self.recoger_carta(yo),
            0x10_0010 => self.leer_cartucho(),
            _ => r(i),
        }
    }

    fn recoger_carta(&mut self, yo: usize) -> u32 {
        let s = &mut self.suyo[yo];
        match s.cartas.pop_front() {
            Some(v) => {
                s.ultima = v;
                if s.cartas.is_empty() && self.suyo[1 - yo].correo & 4 != 0 {
                    self.avisar(1 - yo, DE_VACIA);
                }
                v
            }
            None => {
                s.correo |= 0x4000;
                s.ultima
            }
        }
    }

    fn leer_cartucho(&mut self) -> u32 {
        let (a, queda) = self.lectura;
        if queda == 0 {
            return u32::MAX;
        }
        let v = match self.orden[0] {
            0xB7 => le32(&self.cartucho, a as usize).unwrap_or(0),
            // De qué marca es.
            _ => 0x0000_3FC2,
        };
        self.lectura = (a.wrapping_add(4), queda.saturating_sub(4));
        if queda <= 4 {
            for n in 0..2 {
                if self.r[n][0x1A1] & 0x40 != 0 {
                    self.avisar(n, DE_CARTUCHO);
                }
            }
        }
        v
    }

    /// Escribe en los registros. `v` ocupa `n` bytes.
    fn poner_chip(&mut self, yo: usize, a: u32, v: u32, n: usize) {
        let a = (a & 0xFF_FFFF) as usize;
        if a < 0x1000 {
            self.r[yo][a..a + n].copy_from_slice(&v.to_le_bytes()[..n]);
        }
        let i = a & !3;
        let toca = |b: usize| (a..a + n).contains(&b);
        let entero = le32(&self.r[yo], i).unwrap_or(0);
        match i {
            0x04 if a < 6 => self.suyo[yo].pantalla = entero as u16,
            0xB0..0xE0 if toca((i - 0xB0) / 12 * 12 + 0xBB) => {
                let c = (i - 0xB0) / 12;
                let desde = 0xB0 + c * 12;
                let r = |k: usize| le32(&self.r[yo], desde + k).unwrap_or(0) & 0x0FFF_FFFF;
                self.suyo[yo].mudanzas[c] = (r(0), r(4));
                self.mudar_si(yo, c, 0);
            }
            0x100..0x110 => {
                let t = &mut self.suyo[yo].relojes[(i / 4) & 3];
                let modo = (entero >> 16) as u16;
                if modo & 0x80 != 0 && t.modo & 0x80 == 0 {
                    (t.cuenta, t.resto) = (entero & 0xFFFF, 0);
                }
                (t.vuelve, t.modo) = (entero as u16, modo);
            }
            0x180 if toca(0x181) => {
                self.suyo[yo].dice = entero as u16;
                if entero & 0x2000 != 0 && self.suyo[1 - yo].dice & 0x4000 != 0 {
                    self.avisar(1 - yo, DE_SEGUIR);
                }
            }
            0x184 => {
                let v = entero as u16;
                if v & 8 != 0 {
                    self.suyo[1 - yo].cartas.clear();
                }
                let s = &mut self.suyo[yo];
                let antes = s.correo;
                s.correo = v & 0x8404 | antes & 0x4000 & !v;
                let hay = !s.cartas.is_empty();
                if v & 0x400 != 0 && antes & 0x400 == 0 && hay {
                    self.avisar(yo, DE_CARTA);
                }
                if v & 4 != 0 && antes & 4 == 0 && self.suyo[1 - yo].cartas.is_empty() {
                    self.avisar(yo, DE_VACIA);
                }
            }
            0x188 => {
                let otro = &mut self.suyo[1 - yo];
                if otro.cartas.len() < COLA {
                    otro.cartas.push_back(v);
                    if otro.correo & 0x400 != 0 {
                        self.avisar(1 - yo, DE_CARTA);
                    }
                } else {
                    self.suyo[yo].correo |= 0x4000;
                }
            }
            0x1A4 if toca(0x1A7) && entero >> 31 != 0 => self.pedir_al_cartucho(yo, entero),
            0x1A8 | 0x1AC => {
                for k in a..a + n {
                    self.orden[k & 7] = self.r[yo][k];
                }
            }
            0x1C0 if yo == 1 && toca(0x1C2) => {
                // Ni la pantalla táctil ni la memoria del sistema tienen nada que decir.
                self.r[1][0x1C2..0x1C4].fill(0);
                if entero & 0x4000 != 0 {
                    self.avisar(1, DE_SERIE);
                }
            }
            0x208 => self.suyo[yo].atiende = entero & 1 != 0,
            0x210 => self.suyo[yo].pide = entero,
            0x214 => {
                // Un uno dice que ya se ha atendido.
                let v = v << (8 * (a & 3));
                self.suyo[yo].hay &= !v;
            }
            0x244 if yo == 0 && toca(0x247) => self.reparto = self.r[0][0x247],
            0x280..0x2A0 if yo == 0 => self.dividir(),
            0x2B0..0x2C0 if yo == 0 => {
                let r = &self.r[0];
                let doble = u64::from(le32(r, 0x2B8).unwrap_or(0))
                    | u64::from(le32(r, 0x2BC).unwrap_or(0)) << 32;
                let v = if r[0x2B0] & 1 != 0 {
                    doble
                } else {
                    doble & 0xFFFF_FFFF
                };
                self.r[0][0x2B4..0x2B8].copy_from_slice(&(v.isqrt() as u32).to_le_bytes());
            }
            0x300 if yo == 1 && toca(0x301) => self.suyo[1].parar = entero >> 14 & 3 == 2,
            0x400..0x500 if yo == 1 => self.voz(i, toca(i | 3)),
            _ => {}
        }
    }

    fn dividir(&mut self) {
        let r = &self.r[0];
        let doble = |a: usize| {
            i64::from(le32(r, a).unwrap_or(0)) | i64::from(le32(r, a + 4).unwrap_or(0)) << 32
        };
        let (mut n, mut d) = (doble(0x290), doble(0x298));
        let modo = r[0x280] & 3;
        if modo == 0 {
            n = n as i32 as i64;
        }
        if modo != 2 {
            d = d as i32 as i64;
        }
        let (q, resto) = if d == 0 {
            (if n < 0 { 1 } else { -1 }, n)
        } else {
            (n.wrapping_div(d), n.wrapping_rem(d))
        };
        self.r[0][0x2A0..0x2A8].copy_from_slice(&q.to_le_bytes());
        self.r[0][0x2A8..0x2B0].copy_from_slice(&resto.to_le_bytes());
    }

    fn pedir_al_cartucho(&mut self, yo: usize, como: u32) {
        let palabras = match como >> 24 & 7 {
            0 => 0,
            7 => 4,
            n => 0x100 << n,
        };
        let a = u32::from_be_bytes([self.orden[1], self.orden[2], self.orden[3], self.orden[4]]);
        self.lectura = (a, palabras);
        self.r[yo][0x1A7] &= 0x7F;
        if palabras == 0 && self.r[yo][0x1A1] & 0x40 != 0 {
            self.avisar(yo, DE_CARTUCHO);
        }
        for c in 0..4 {
            self.mudar_si(yo, c, if yo == 0 { 5 } else { 2 });
        }
    }

    /// Una voz: si se acaba de encender, empieza.
    fn voz(&mut self, i: usize, enciende: bool) {
        let n = (i / 16) & 15;
        let r = |k: usize| le32(&self.r[1], 0x400 + n * 16 + k).unwrap_or(0);
        let (como, desde, tiempo, mide) = (r(0), r(4), r(8), r(12));
        let v = &mut self.voces[n];
        let divide = [1.0, 2.0, 4.0, 16.0][(como >> 8 & 3) as usize];
        v.volumen = (como & 127) as f32 / 127.0 / divide;
        v.lado = (como >> 16 & 127) as u8;
        v.periodo = 0x1_0000 - (tiempo & 0xFFFF);
        let suena = como >> 31 != 0;
        if i & 12 != 0 || !enciende || suena == v.suena {
            return;
        }
        v.suena = suena;
        if suena {
            v.clase =
                [Clase::De8, Clase::De16, Clase::Adpcm, Clase::Hecha][(como >> 29 & 3) as usize];
            v.ciclo = (como >> 24 & 7) as u8;
            v.repite = como >> 27 & 3 == 1;
            v.desde = desde & 0x07FF_FFFC;
            v.vuelve = (tiempo >> 16) * 4;
            v.mide = v.vuelve.saturating_add((mide & 0x3F_FFFF) * 4);
            let mut suya = *v;
            suya.empezar(self);
            self.voces[n] = suya;
        }
    }

    /// Pone en marcha una mudanza de memoria, si es de las que esperan esto.
    fn mudar_si(&mut self, yo: usize, c: usize, cuando: u32) {
        let i = 0xB0 + c * 12;
        let r = |k: usize| le32(&self.r[yo], i + k).unwrap_or(0);
        let modo = r(8);
        let espera = if yo == 0 {
            modo >> 27 & 7
        } else {
            modo >> 28 & 3
        };
        if modo >> 31 == 0 || espera != cuando {
            return;
        }
        let (largo, tope) = (
            modo & 0x400_0000 != 0,
            if yo == 0 { 0x20_0000 } else { 0x1_0000 },
        );
        let mut cuantos = match modo & (tope - 1) {
            0 => tope,
            n => n,
        };
        let repite = modo & 0x200_0000 != 0 && cuando != 0;
        if cuando == 5 || yo == 1 && cuando == 2 {
            // Del cartucho sale lo que se haya pedido, aunque la mudanza diga menos de una vez.
            cuantos = cuantos.max(self.lectura.1 / 4).min(tope);
        }
        let ancho = if largo { 4 } else { 2 };
        let paso = |como: u32| match como & 3 {
            0 | 3 => ancho,
            1 => 0_u32.wrapping_sub(ancho),
            _ => 0,
        };
        let (pa, pd) = (paso(modo >> 21), paso(modo >> 23));
        let ((mut d, mut o), vuelve) = (self.suyo[yo].mudanzas[c], r(4) & 0x0FFF_FFFF);
        let mut m = Vista { p: self, yo };
        for _ in 0..cuantos {
            if largo {
                let v = m.leer32(d & !3);
                m.poner32(o & !3, v);
            } else {
                let v = m.leer16(d & !1);
                m.poner16(o & !1, v);
            }
            (d, o) = (d.wrapping_add(pd), o.wrapping_add(pa));
        }
        let sigue = if modo >> 21 & 3 == 3 { vuelve } else { o };
        self.suyo[yo].mudanzas[c] = (d, sigue);
        if !repite || cuando == 5 && self.lectura.1 == 0 {
            self.r[yo][i + 11] &= 0x7F;
        }
        if modo & 0x4000_0000 != 0 {
            self.avisar(yo, 8 + c as u32);
        }
    }

    fn pasar(&mut self, vueltas: u32) {
        self.en_linea += vueltas;
        while self.en_linea >= LINEA {
            self.en_linea -= LINEA;
            self.linea = (self.linea + 1) % LINEAS;
            for n in 0..2 {
                let como = self.suyo[n].pantalla;
                if self.linea == PANTALLA {
                    if como & 8 != 0 {
                        self.avisar(n, DE_PANTALLA);
                    }
                    for c in 0..4 {
                        self.mudar_si(n, c, 1);
                    }
                }
                if como & 32 != 0 && self.linea == como >> 8 | (como & 0x80) << 1 {
                    self.avisar(n, 2);
                }
                if como & 16 != 0 {
                    self.avisar(n, 1);
                }
            }
        }
        for s in &mut self.suyo {
            let mut llega = false;
            for (n, t) in s.relojes.iter_mut().enumerate() {
                if t.modo & 0x80 == 0 {
                    llega = false;
                    continue;
                }
                if t.modo & 4 != 0 && n > 0 {
                    t.cuenta += u32::from(llega);
                } else {
                    let mueve = [0, 6, 8, 10][usize::from(t.modo & 3)];
                    let total = t.resto + vueltas;
                    t.resto = total & ((1 << mueve) - 1);
                    t.cuenta += total >> mueve;
                }
                llega = t.cuenta > 0xFFFF;
                if llega {
                    let vuelta = 0x1_0000 - u32::from(t.vuelve);
                    t.cuenta = u32::from(t.vuelve) + (t.cuenta - 0x1_0000) % vuelta;
                    if t.modo & 0x40 != 0 {
                        s.hay |= 8 << n;
                    }
                }
            }
        }
    }
}

impl nds::Memoria for Placa {
    fn byte(&self, a: u32) -> u8 {
        self.donde(1, a)
            .and_then(|(m, i)| m.get(i))
            .copied()
            .unwrap_or(0)
    }
}

impl Vista<'_> {
    fn gastar(&mut self) {
        self.p.suyo[self.yo].vueltas += 1;
    }
}

impl Memoria for Vista<'_> {
    fn leer8(&mut self, a: u32) -> u8 {
        self.gastar();
        if a >> 24 == 4 {
            return (self.p.leer_chip(self.yo, a) >> (8 * (a & 3))) as u8;
        }
        self.p
            .donde(self.yo, a)
            .and_then(|(m, i)| m.get(i))
            .copied()
            .unwrap_or(0)
    }

    fn leer16(&mut self, a: u32) -> u16 {
        self.gastar();
        if a >> 24 == 4 {
            return (self.p.leer_chip(self.yo, a) >> (8 * (a & 2))) as u16;
        }
        self.p.donde(self.yo, a).map_or(0, |(m, i)| corto(m, i))
    }

    fn leer32(&mut self, a: u32) -> u32 {
        self.gastar();
        if a >> 24 == 4 {
            return self.p.leer_chip(self.yo, a);
        }
        self.p
            .donde(self.yo, a)
            .map_or(0, |(m, i)| le32(m, i).unwrap_or(0))
    }

    fn poner8(&mut self, a: u32, v: u8) {
        self.gastar();
        if a >> 24 == 4 {
            self.p.poner_chip(self.yo, a, v.into(), 1);
        } else {
            self.p.guardar(self.yo, a, &[v]);
        }
    }

    fn poner16(&mut self, a: u32, v: u16) {
        self.gastar();
        if a >> 24 == 4 {
            self.p.poner_chip(self.yo, a, v.into(), 2);
        } else {
            self.p.guardar(self.yo, a, &v.to_le_bytes());
        }
    }

    fn poner32(&mut self, a: u32, v: u32) {
        self.gastar();
        if a >> 24 == 4 {
            self.p.poner_chip(self.yo, a, v, 4);
        } else {
            self.p.guardar(self.yo, a, &v.to_le_bytes());
        }
    }

    fn coger16(&mut self, a: u32) -> u16 {
        self.p.suyo[self.yo].vueltas += self.yo as u32;
        self.leer16(a)
    }

    fn coger32(&mut self, a: u32) -> u32 {
        self.p.suyo[self.yo].vueltas += self.yo as u32;
        self.leer32(a)
    }

    fn leer_aparte(&mut self, que: u32) -> u32 {
        match que {
            0x0_0F00 => 0x4105_9461,
            0x9_0F01 => self.p.datos_en | 0xA,
            0x1_0F00 => 0x0005_2078,
            _ => 0,
        }
    }

    fn poner_aparte(&mut self, que: u32, v: u32) {
        match que {
            0x9_0F01 => self.p.datos_en = v & 0xFFFF_F000,
            // Esperar a que pase algo.
            0x7_0F80 | 0x7_0F88 | 0x7_0F82 => self.p.suyo[self.yo].parar = true,
            _ => {}
        }
    }
}

struct Ds {
    cpu: [Arm; 2],
    placa: Placa,
    /// Lo que cada uno debe o ha corrido de más.
    debe: [i32; 2],
    /// Espera a que el juego apunte uno de estos avisos, y desde dónde.
    espera: [Option<(u32, u32)>; 2],
    fase: u32,
    para_turno: i32,
    colgada: bool,
}

/// Cada capa dice en qué parte del cartucho va y cuánto ocupa.
pub fn maquina(capas: &[Vec<u8>]) -> Res<Box<dyn Maquina>> {
    let mut cartucho = Vec::new();
    for c in capas {
        let (donde, mide) = (le32(c, 0)? as usize, le32(c, 4)? as usize);
        let suyo = trozo(c, 8, mide.min(c.len() - 8))?;
        let fin = donde.checked_add(suyo.len()).filter(|f| *f <= MAX_CARTUCHO);
        let fin = fin.ok_or(Falla::Demasiado)?;
        if cartucho.len() < fin {
            cartucho.resize(fin, 0);
        }
        cartucho[donde..fin].copy_from_slice(suyo);
    }
    let mut placa = Placa {
        principal: vec![0; PRINCIPAL],
        compartida: vec![0; COMPARTIDA],
        instrucciones: vec![0; 0x8000],
        datos: vec![0; 0x4000],
        datos_en: 0x0080_0000,
        propia: vec![0; 0x1_0000],
        imagen: vec![0; 0x10_0000],
        sistema: [[0; 0x40]; 2],
        r: [vec![0; 0x1000], vec![0; 0x1000]],
        suyo: Default::default(),
        reparto: 3,
        cartucho,
        orden: [0; 8],
        lectura: (0, 0),
        linea: 0,
        en_linea: 0,
        voces: [Voz::default(); 16],
    };
    // Los saltos de los avisos caen en el 0x18: delante no hay nada a lo que volver.
    for (yo, rutina) in [&RUTINA_9[..], &RUTINA_7].into_iter().enumerate() {
        placa.sistema[yo][4..8].copy_from_slice(&0xEAFF_FFFE_u32.to_le_bytes());
        for (i, op) in rutina.iter().enumerate() {
            placa.sistema[yo][0x18 + i * 4..0x1C + i * 4].copy_from_slice(&op.to_le_bytes());
        }
    }
    let mut cpu = [Arm::new(true), Arm::new(false)];
    cpu[0].base = 0xFFFF_0000;
    let c = trozo(&placa.cartucho, 0, 0x170)?.to_vec();
    for (yo, pilas) in [
        [0x0080_3FC0, 0x0080_3FA0, 0x0080_3EC0],
        [0x0380_FFDC, 0x0380_FFB0, 0x0380_FF00],
    ]
    .into_iter()
    .enumerate()
    {
        let i = 0x20 + yo * 16;
        let [de, entra, a, mide] = [0, 4, 8, 12].map(|k| le32(&c, i + k).unwrap_or(0));
        let programa = placa.cartucho.get(de as usize..).unwrap_or_default();
        let programa = programa[..programa.len().min(mide as usize).min(PRINCIPAL)].to_vec();
        for (k, v) in programa.iter().enumerate() {
            placa.guardar(yo, a.wrapping_add(k as u32), &[*v]);
        }
        for (modo, pila) in [SUPERVISOR, AVISO, SISTEMA].into_iter().zip(pilas) {
            cpu[yo].poner_estado(modo);
            cpu[yo].r[13] = pila;
        }
        (cpu[yo].r[12], cpu[yo].r[14]) = (entra, entra);
        cpu[yo].pc = entra & !3;
        if entra >> 24 != 2 && entra >> 24 != 3 {
            return Err(Falla::Danado);
        }
    }
    // Lo que deja el arranque en la memoria: la ficha del cartucho, de qué marca es y que ha ido bien.
    placa.guardar(0, 0x027F_FE00, &c);
    for a in [0x027F_F800_u32, 0x027F_FC00] {
        placa.guardar(0, a, &0x0000_3FC2_u32.to_le_bytes());
        placa.guardar(0, a + 4, &0x0000_3FC2_u32.to_le_bytes());
    }
    placa.guardar(0, 0x027F_FC40, &1_u16.to_le_bytes());
    for s in &mut placa.suyo {
        s.correo = 0;
    }
    Ok(Box::new(Ds {
        cpu,
        placa,
        debe: [0; 2],
        espera: [None; 2],
        fase: 0,
        para_turno: 0,
        colgada: false,
    }))
}

impl Ds {
    /// Dónde apunta el juego los avisos que ha atendido.
    fn apuntados(&self, yo: usize) -> u32 {
        if yo == 0 {
            self.placa.datos_en + 0x3FF8
        } else {
            0x0380_FFF8
        }
    }

    /// Un turno de uno de los dos.
    fn correr(&mut self, yo: usize) {
        self.debe[yo] += TURNO;
        while self.debe[yo] > 0 && !self.colgada {
            let s = &self.placa.suyo[yo];
            if s.hay & s.pide != 0 {
                self.cpu[yo].parado = false;
                if s.atiende {
                    self.cpu[yo].aviso();
                }
            }
            if let Some((cuales, desde)) = self.espera[yo]
                && self.cpu[yo].pc == desde
            {
                let a = self.apuntados(yo);
                let mut m = Vista {
                    p: &mut self.placa,
                    yo,
                };
                let ya = m.leer32(a);
                if ya & cuales != 0 {
                    m.poner32(a, ya & !cuales);
                    self.espera[yo] = None;
                } else {
                    self.cpu[yo].parado = true;
                }
            }
            if self.cpu[yo].parado {
                self.debe[yo] = 0;
                return;
            }
            (self.placa.suyo[yo].vueltas, self.cpu[yo].vueltas) = (0, 0);
            let mut m = Vista {
                p: &mut self.placa,
                yo,
            };
            self.cpu[yo].paso(&mut m);
            if let Some(n) = self.cpu[yo].pide.take() {
                self.sistema(yo, n);
            }
            let s = &mut self.placa.suyo[yo];
            self.cpu[yo].parado |= std::mem::take(&mut s.parar);
            self.debe[yo] -= (s.vueltas + self.cpu[yo].vueltas) as i32;
            let a = self.cpu[yo].pc >> 24;
            self.colgada |= !matches!(a, 0..=3 | 6 | 0xFF);
        }
    }

    fn sistema(&mut self, yo: usize, n: u8) {
        let [a, b, c, _] = [0, 1, 2, 3].map(|i| self.cpu[yo].r[i]);
        let apuntados = self.apuntados(yo);
        let mut m = Vista {
            p: &mut self.placa,
            yo,
        };
        match n {
            0x03 => self.debe[yo] -= (a & 0xFFFF) as i32 * 4,
            0x04 | 0x05 => {
                let cuales = if n == 5 { 1 } else { b };
                if n == 5 || a != 0 {
                    let ya = m.leer32(apuntados);
                    m.poner32(apuntados, ya & !cuales);
                }
                m.p.suyo[yo].atiende = true;
                self.espera[yo] = Some((cuales, self.cpu[yo].pc));
            }
            0x06 | 0x07 => self.cpu[yo].parado = true,
            0x09 => {
                let (a, b) = (a as i32, b as i32);
                let (q, r) = if b == 0 {
                    (a.signum(), a)
                } else {
                    (a.wrapping_div(b), a.wrapping_rem(b))
                };
                self.cpu[yo].r[0] = q as u32;
                self.cpu[yo].r[1] = r as u32;
                self.cpu[yo].r[3] = q.unsigned_abs();
            }
            0x0B | 0x0C => {
                let largo = n == 0x0C || c & 0x400_0000 != 0;
                let mut cuantos = c & 0x1F_FFFF;
                if n == 0x0C {
                    cuantos = cuantos.next_multiple_of(8);
                }
                portatil::copiar(
                    &mut m,
                    a,
                    b,
                    cuantos.min(0x10_0000),
                    largo,
                    c & 0x100_0000 != 0,
                );
            }
            0x0D => self.cpu[yo].r[0] = a.isqrt(),
            0x0E => {
                let mut v = a & 0xFFFF;
                for i in 0..c.min(PRINCIPAL as u32) {
                    v ^= u32::from(m.leer8(b.wrapping_add(i)));
                    for _ in 0..8 {
                        v = if v & 1 != 0 { v >> 1 ^ 0xA001 } else { v >> 1 };
                    }
                }
                self.cpu[yo].r[0] = v;
            }
            0x11..=0x18 => {
                let v = match n {
                    0x11 | 0x12 => m.sin_repetir(a),
                    0x13 => m.de_huffman(a),
                    0x14 | 0x15 => m.sin_contar(a),
                    _ => m.sumando(a, n == 0x18),
                };
                // De dos en dos: la memoria de la imagen no admite menos.
                for (i, v) in v.chunks(2).enumerate() {
                    let v = u16::from_le_bytes([v[0], v.get(1).copied().unwrap_or(0)]);
                    m.poner16((b & !1).wrapping_add(i as u32 * 2), v);
                }
            }
            0x1A => {
                let v = f64::from(a & 63) / 64.0 * std::f64::consts::FRAC_PI_2;
                self.cpu[yo].r[0] = (v.sin() * 32_768.0) as u32;
            }
            0x1B => {
                let v = 2_f64.powf(f64::from(a.min(767)) / 768.0) - 1.0;
                self.cpu[yo].r[0] = (v * 65_536.0).round() as u32;
            }
            0x1C => {
                // Cuanto más bajo, más se divide después: así no se pierden decimales.
                let d = a.min(723) as i32 - 723;
                let por = match d {
                    ..-240 => 16.0,
                    -240..-120 => 4.0,
                    -120..-60 => 2.0,
                    _ => 1.0,
                };
                let v = 10_f64.powf(f64::from(d) / 200.0) * 127.0 * por;
                self.cpu[yo].r[0] = if d <= -723 {
                    0
                } else {
                    v.min(127.0).round() as u32
                };
            }
            _ => {}
        }
    }
}

impl Maquina for Ds {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        for s in sale {
            self.fase += RELOJ;
            let vueltas = self.fase / RITMO;
            self.fase %= RITMO;
            self.para_turno += vueltas as i32;
            while self.para_turno > 0 && !self.colgada {
                self.para_turno -= TURNO;
                self.correr(0);
                self.correr(1);
                self.placa.pasar(TURNO as u32);
            }
            let como = u32::from(corto(&self.placa.r[1], 0x500));
            let mut voces = self.placa.voces;
            let suma = mezclar(&mut voces, &self.placa);
            self.placa.voces = voces;
            let volumen = if como & 0x8000 != 0 {
                (como & 127) as f32 / 127.0
            } else {
                0.0
            };
            *s = suma.map(|v| (v * volumen * 16_000.0).clamp(-32_768.0, 32_767.0) as i16);
        }
    }

    fn acabada(&self) -> bool {
        self.colgada
    }
}
