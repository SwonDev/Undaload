//! Lo justo de una PlayStation para que un programa toque: su procesador, sus relojes, el chip de sonido y las rutinas
//! del sistema, que aquí están escritas de nuevo. Sin imagen, sin disco y sin mandos. Escrito desde la documentación
//! pública de la consola.

use crate::spu::Spu;
use crate::{Falla, Maquina, Res};

/// Vueltas del procesador por cada muestra de sonido.
const POR_MUESTRA: u32 = 768;
/// Las que gasta una instrucción, contando lo que espera a la memoria.
const POR_INSTRUCCION: i64 = 2;
const RELOJ: u32 = 33_868_800;
const MEMORIA: usize = 2 << 20;
/// Instrucciones que pueden gastar, entre una muestra y la siguiente, las rutinas que se llaman desde un aviso.
const MAX_AVISO: u32 = 4_000_000;
/// Rutinas que pueden estar a medias a la vez, llamadas unas desde otras.
const MAX_HONDO: u8 = 8;
/// Una rutina que vuelva aquí ha acabado.
const VUELTA: u32 = 0x1FC0_0F00;
/// Donde se sale de un aviso.
const SALIDA: u32 = 0x1FC0_0F10;

#[derive(Clone, Copy, Default)]
struct Suceso {
    clase: u32,
    cual: u32,
    modo: u32,
    rutina: u32,
    puesto: bool,
    listo: bool,
    abierto: bool,
}

#[derive(Clone, Copy, Default)]
struct Contador {
    cuenta: u32,
    modo: u16,
    meta: u16,
    /// Lo que sobra de la última vez, en vueltas del procesador.
    resto: u32,
    aviso: bool,
}

/// Los registros que se guardan al atender un aviso o al cambiar de hilo.
#[derive(Clone, Copy)]
struct Estado {
    r: [u32; 32],
    hi: u32,
    lo: u32,
    pc: u32,
    sr: u32,
}

struct Psx {
    ram: Box<[u8; MEMORIA]>,
    rapida: [u8; 1024],
    spu: Spu,
    r: [u32; 32],
    hi: u32,
    lo: u32,
    pc: u32,
    sigue: u32,
    sr: u32,
    causa: u32,
    /// Lo que ha pasado y a lo que se hace caso.
    estado: u32,
    mascara: u32,
    contadores: [Contador; 4],
    dma: [u32; 0x20],
    sucesos: Vec<Suceso>,
    cadenas: [u32; 4],
    /// Por dónde quiere salir el programa de los avisos, si lo ha dicho.
    gancho: u32,
    guardado: Option<Estado>,
    hilos: Vec<Option<Estado>>,
    hilo: usize,
    monton: (u32, u32),
    azar: u32,
    pantalla: u32,
    cada_pantalla: u32,
    /// Vueltas por delante o por detrás de la muestra.
    debe: i64,
    colgada: bool,
    /// Lo que les queda a las rutinas de los avisos, y cuántas hay a medias.
    quedan: u32,
    hondo: u8,
    /// Ha escrito algo o ha mirado un reloj: no está esperando sin más.
    hace: bool,
    /// Dónde da vueltas, si las da, y cómo estaba todo la última vez que pasó.
    vuelta: (u32, u64),
}

fn u32_en(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4)
        .map_or(0, |t| u32::from_le_bytes([t[0], t[1], t[2], t[3]]))
}

/// El primero de los programas dice por dónde se empieza; los demás solo se ponen encima.
pub fn maquina(programas: &[Vec<u8>], refresco: Option<u32>) -> Res<Box<dyn Maquina>> {
    let mut psx = Psx::nueva();
    for (n, p) in programas.iter().enumerate() {
        psx.cargar(p, n == 0)?;
    }
    psx.pantallas(refresco.unwrap_or(60));
    Ok(Box::new(psx))
}

impl Maquina for Psx {
    fn ritmo(&self) -> u32 {
        44_100
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        for s in sale {
            *s = self.muestra();
        }
    }

    fn acabada(&self) -> bool {
        self.colgada
    }
}

impl Psx {
    fn nueva() -> Self {
        Self {
            ram: Box::new([0; MEMORIA]),
            rapida: [0; 1024],
            spu: Spu::nuevo(),
            r: [0; 32],
            hi: 0,
            lo: 0,
            pc: 0,
            sigue: 4,
            sr: 0x4000_0401,
            causa: 0,
            estado: 0,
            mascara: 0,
            contadores: [Contador::default(); 4],
            dma: [0; 0x20],
            sucesos: vec![Suceso::default(); 64],
            cadenas: [0; 4],
            gancho: 0,
            guardado: None,
            hilos: vec![None; 8],
            hilo: 0,
            monton: (0, 0),
            azar: 1,
            pantalla: 0,
            cada_pantalla: RELOJ / 60,
            debe: 0,
            colgada: false,
            quedan: MAX_AVISO,
            hondo: 0,
            hace: false,
            vuelta: (0, 0),
        }
    }

    /// Un programa: 2 KB que dicen dónde va y por dónde empieza, y él.
    fn cargar(&mut self, b: &[u8], manda: bool) -> Res<()> {
        if !b.starts_with(b"PS-X EXE") || b.len() < 0x800 {
            return Err(Falla::Danado);
        }
        let donde = (u32_en(b, 0x18) & 0x1F_FFFF) as usize;
        let suyo = &b[0x800..];
        let n = suyo.len().min(MEMORIA - donde);
        self.ram[donde..donde + n].copy_from_slice(&suyo[..n]);
        if manda {
            self.ir(u32_en(b, 0x10));
            self.r[28] = u32_en(b, 0x14);
            let pila = u32_en(b, 0x30);
            self.r[29] = if pila == 0 {
                0x801F_FF00
            } else {
                pila.wrapping_add(u32_en(b, 0x34))
            };
            self.r[30] = self.r[29];
            self.r[31] = VUELTA;
        }
        Ok(())
    }

    fn pantallas(&mut self, por_segundo: u32) {
        self.cada_pantalla = RELOJ / por_segundo.clamp(25, 120);
    }

    fn ir(&mut self, a: u32) {
        self.pc = a;
        self.sigue = a.wrapping_add(4);
    }

    /// Deja correr el programa lo que dura una muestra, y la saca.
    fn muestra(&mut self) -> [i16; 2] {
        self.debe += i64::from(POR_MUESTRA);
        self.quedan = MAX_AVISO;
        while self.debe > 0 && !self.colgada {
            if self.sr & 1 != 0 && self.estado & self.mascara != 0 && self.guardado.is_none() {
                self.atender();
            }
            // Sin nada que hacer hasta el próximo aviso, el tiempo pasa solo.
            if self.pc == VUELTA || self.da_vueltas() {
                self.debe = 0;
                break;
            }
            self.instruccion();
            self.debe -= POR_INSTRUCCION;
        }
        self.relojes();
        self.spu.paso()
    }

    /// ¿Está esperando? Pasa por el mismo sitio con los mismos registros y sin haber hecho nada entre medias.
    fn da_vueltas(&mut self) -> bool {
        // Se mira solo donde ha saltado hacia atrás.
        if self.pc != self.vuelta.0 || self.sigue != self.pc.wrapping_add(4) {
            return false;
        }
        let huella = self.r.iter().fold(u64::from(self.hi ^ self.lo), |h, r| {
            (h ^ u64::from(*r)).wrapping_mul(0x100_0000_01B3)
        });
        let igual = !self.hace && self.vuelta.1 == huella;
        self.hace = false;
        self.vuelta.1 = huella;
        igual
    }

    /// Lo que cuesta mover `n` cosas de una vez.
    fn gastar(&mut self, n: u32) {
        self.debe -= i64::from(n);
        self.quedan = self.quedan.saturating_sub(n);
    }

    fn relojes(&mut self) {
        self.pantalla += POR_MUESTRA;
        if self.pantalla >= self.cada_pantalla {
            self.pantalla -= self.cada_pantalla;
            self.estado |= 1;
        }
        for n in 0..3 {
            let c = &mut self.contadores[n];
            let rapido = match n {
                // Uno cuenta puntos de la pantalla y otro líneas, si se les pide; el tercero, de ocho en ocho.
                0 if c.modo & 0x100 != 0 => 8,
                1 if c.modo & 0x100 != 0 => 2153,
                2 if c.modo & 0x200 != 0 => 8,
                _ => 1,
            };
            let total = c.resto + POR_MUESTRA;
            c.resto = total % rapido;
            let antes = c.cuenta;
            c.cuenta += total / rapido;
            let meta = u32::from(c.meta);
            let llega = meta != 0 && antes < meta && c.cuenta >= meta;
            if llega && c.modo & 0x10 != 0 || c.cuenta > 0xFFFF && c.modo & 0x20 != 0 {
                self.estado |= 1 << (4 + n);
            }
            if llega {
                c.modo |= 0x800;
                if c.modo & 8 != 0 {
                    c.cuenta = (c.cuenta - meta) % meta;
                }
            }
            c.cuenta &= 0xFFFF;
        }
    }

    // La memoria.

    fn donde(a: u32) -> u32 {
        a & 0x1FFF_FFFF
    }

    /// Cuatro bytes de la memoria grande, que se repite.
    fn palabra(&self, a: u32) -> u32 {
        let i = a as usize & (MEMORIA - 4);
        u32::from_le_bytes([
            self.ram[i],
            self.ram[i + 1],
            self.ram[i + 2],
            self.ram[i + 3],
        ])
    }

    fn leer(&mut self, a: u32, n: usize) -> u32 {
        let f = Self::donde(a);
        if f < 0x80_0000 {
            // Lo que se pide va siempre dentro de una palabra.
            return self.palabra(f) >> (8 * (f & 3)) & (u32::MAX >> (32 - 8 * n));
        }
        match f {
            0x1F80_0000..0x1F80_0400 => (0..n).fold(0, |v, k| {
                v | u32::from(self.rapida[(f as usize + k) & 1023]) << (8 * k)
            }),
            0x1F80_1C00..0x1F80_1E80 => {
                self.hace = true;
                let i = (f - 0x1F80_1C00) as usize;
                let bajo = u32::from(self.spu.leer(i & !1));
                match n {
                    1 => bajo >> (8 * (i & 1)) & 0xFF,
                    2 => bajo,
                    _ => bajo | u32::from(self.spu.leer(i + 2)) << 16,
                }
            }
            0x1F80_1070 => self.estado,
            0x1F80_1074 => self.mascara,
            0x1F80_1080..0x1F80_1100 => self.dma[(f - 0x1F80_1080) as usize / 4],
            0x1F80_1100..0x1F80_1130 => {
                self.hace = true;
                let c = &self.contadores[(f >> 4 & 3) as usize];
                match f & 15 {
                    0 => {
                        (c.cuenta
                            + if c.modo & 0x300 == 0 {
                                (i64::from(POR_MUESTRA) - self.debe).max(0) as u32
                            } else {
                                0
                            })
                            & 0xFFFF
                    }
                    4 => u32::from(c.modo),
                    8 => u32::from(c.meta),
                    _ => 0,
                }
            }
            // El chip de la imagen siempre está listo, y va cambiando de media pantalla.
            0x1F80_1814 => {
                self.hace = true;
                self.azar ^= 0x8000_0000;
                0x1C00_0000 | self.azar & 0x8000_0000
            }
            // Las rutinas del sistema no se leen: solo se salta a ellas.
            0x1FC0_0000..0x1FC8_0000 => 0,
            _ => 0,
        }
    }

    fn poner(&mut self, a: u32, v: u32, n: usize) {
        self.hace = true;
        // Con la memoria apartada, el programa está limpiando la rápida del procesador.
        if self.sr & 0x1_0000 != 0 {
            return;
        }
        let f = Self::donde(a);
        match f {
            0..0x80_0000 => {
                let i = f as usize & (MEMORIA - 1);
                for k in 0..n.min(MEMORIA - i) {
                    self.ram[i + k] = (v >> (8 * k)) as u8;
                }
            }
            0x1F80_0000..0x1F80_0400 => {
                for k in 0..n {
                    self.rapida[(f as usize + k) & 1023] = (v >> (8 * k)) as u8;
                }
            }
            0x1F80_1C00..0x1F80_1E80 => {
                let i = (f - 0x1F80_1C00) as usize & !1;
                self.spu.escribir(i, v as u16);
                if n == 4 {
                    self.spu.escribir(i + 2, (v >> 16) as u16);
                }
            }
            0x1F80_1070 => self.estado &= v,
            0x1F80_1074 => self.mascara = v & 0x7FF,
            0x1F80_1080..0x1F80_1100 => self.poner_dma((f - 0x1F80_1080) as usize / 4, v),
            0x1F80_1100..0x1F80_1130 => {
                let c = &mut self.contadores[(f >> 4 & 3) as usize];
                match f & 15 {
                    0 => (c.cuenta, c.resto) = (v & 0xFFFF, 0),
                    4 => (c.modo, c.cuenta, c.resto) = (v as u16 & 0x3FF | 0x400, 0, 0),
                    8 => c.meta = v as u16,
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// Mover memoria de una vez: aquí solo importa la que va y viene del chip de sonido.
    fn poner_dma(&mut self, i: usize, v: u32) {
        if i == 29 {
            let quita = self.dma[29] & !v & 0x7F00_0000;
            self.dma[29] = v & 0x00FF_803F | quita;
            return;
        }
        self.dma[i] = v;
        if i & 3 != 2 || v & 0x0100_0000 == 0 {
            return;
        }
        let canal = i / 4;
        self.dma[i] &= !0x1100_0000;
        if canal == 4 {
            let bloque = self.dma[i - 1];
            let n = (bloque & 0xFFFF)
                .max(1)
                .saturating_mul((bloque >> 16).max(1))
                .min(0x2_0000);
            let mut a = self.dma[i - 2] as usize & (MEMORIA - 4);
            self.gastar(n);
            for _ in 0..n {
                if v & 1 != 0 {
                    let x = self.palabra(a as u32);
                    self.spu.guardar(x as u16);
                    self.spu.guardar((x >> 16) as u16);
                } else {
                    let x = u32::from(self.spu.sacar()) | u32::from(self.spu.sacar()) << 16;
                    self.ram[a..a + 4].copy_from_slice(&x.to_le_bytes());
                }
                a = (a + 4) & (MEMORIA - 4);
            }
        } else if canal == 6 {
            // Una lista vacía para la imagen: hay quien espera a verla hecha.
            let n = self.dma[i - 1] & 0xFFFF;
            self.gastar(n);
            let mut a = self.dma[i - 2] as usize & (MEMORIA - 4);
            for k in 0..n {
                let x = if k + 1 == n {
                    0xFF_FFFF
                } else {
                    a.wrapping_sub(4) as u32 & 0x1F_FFFC
                };
                self.ram[a..a + 4].copy_from_slice(&x.to_le_bytes());
                a = a.wrapping_sub(4) & (MEMORIA - 4);
            }
        }
        if self.dma[29] >> (16 + canal) & 1 != 0 {
            self.dma[29] |= 1 << (24 + canal);
            if self.dma[29] & 0x80_0000 != 0 {
                self.estado |= 8;
            }
        }
    }

    // Los avisos.

    fn foto(&self, pc: u32) -> Estado {
        Estado {
            r: self.r,
            hi: self.hi,
            lo: self.lo,
            pc,
            sr: self.sr,
        }
    }

    fn volver_a(&mut self, e: &Estado) {
        (self.r, self.hi, self.lo, self.sr) = (e.r, e.hi, e.lo, e.sr);
        self.ir(e.pc);
    }

    /// Llama a una rutina del programa y espera a que vuelva.
    fn llamar(&mut self, a: u32, con: &[u32]) -> u32 {
        if self.hondo >= MAX_HONDO {
            self.colgada = true;
            return 0;
        }
        self.hondo += 1;
        let antes = self.foto(self.pc);
        for (i, v) in con.iter().enumerate() {
            self.r[4 + i] = *v;
        }
        self.r[29] = self.r[29].wrapping_sub(0x20);
        self.r[31] = VUELTA;
        self.ir(a);
        while self.pc != VUELTA && !self.colgada && self.pc != SALIDA {
            self.instruccion();
            self.quedan = self.quedan.saturating_sub(1);
            self.colgada |= self.quedan == 0;
        }
        self.hondo -= 1;
        let v0 = self.r[2];
        // Se ha ido por la puerta de los avisos: no hay a dónde volver.
        if self.pc != SALIDA {
            self.volver_a(&antes);
        }
        v0
    }

    fn atender(&mut self) {
        // En medio de un salto se vuelve al salto.
        if self.sigue != self.pc.wrapping_add(4) {
            self.instruccion();
        }
        self.guardado = Some(self.foto(self.pc));
        self.sr &= !1;
        // La pila de los avisos es la del sistema, lejos de la del programa.
        self.r[29] = 0x8000_DF00;
        let toca = self.estado & self.mascara;
        for n in 0..4 {
            let cual = if n == 3 { 0 } else { 4 + n };
            if toca >> cual & 1 != 0 && self.contadores[n].aviso {
                self.estado &= !(1 << cual);
            }
            if toca >> cual & 1 != 0 {
                self.repartir(0xF200_0000 | n as u32, 2);
            }
        }
        for cadena in 0..4 {
            let mut uno = self.cadenas[cadena];
            for _ in 0..32 {
                if uno == 0 || self.guardado.is_none() {
                    break;
                }
                let (siguiente, hace, mira) = (
                    self.leer(uno, 4),
                    self.leer(uno + 4, 4),
                    self.leer(uno + 8, 4),
                );
                let v = if mira == 0 { 0 } else { self.llamar(mira, &[]) };
                if v != 0 && hace != 0 {
                    self.llamar(hace, &[v]);
                }
                uno = siguiente;
            }
        }
        if self.gancho != 0 && self.guardado.is_some() {
            // Como si volviera de donde dejó dicho por dónde salir.
            let g = self.gancho;
            let n: Vec<u32> = (0..12).map(|i| self.leer(g + i * 4, 4)).collect();
            (self.r[31], self.r[29], self.r[30]) = (n[0], n[1], n[2]);
            self.r[16..24].copy_from_slice(&n[3..11]);
            self.r[28] = n[11];
            self.r[2] = 1;
            self.ir(n[0]);
            return;
        }
        self.salir_del_aviso();
    }

    fn salir_del_aviso(&mut self) {
        if let Some(e) = self.guardado.take() {
            self.volver_a(&e);
            // Quien no apague su aviso no puede dejar parado al resto.
            self.estado &= !(self.estado & self.mascara & 0x71);
        }
    }

    fn repartir(&mut self, clase: u32, cual: u32) {
        for i in 0..self.sucesos.len() {
            let s = self.sucesos[i];
            if !s.abierto || !s.puesto || s.clase != clase || s.cual != cual {
                continue;
            }
            if s.modo == 0x1000 && s.rutina != 0 {
                self.llamar(s.rutina, &[]);
            } else {
                self.sucesos[i].listo = true;
            }
        }
    }

    // Las rutinas del sistema.

    fn sistema(&mut self, tabla: u32) {
        let n = self.r[9] & 0xFF;
        let [a, b, c, d] = [self.r[4], self.r[5], self.r[6], self.r[7]];
        let vuelve = self.r[31];
        self.hace = true;
        let mut sale = 0;
        match (tabla, n) {
            (0xA0, 0x13) => {
                let suyos = [31, 29, 30, 16, 17, 18, 19, 20, 21, 22, 23, 28];
                for (i, r) in suyos.into_iter().enumerate() {
                    self.poner(a + i as u32 * 4, self.r[r], 4);
                }
            }
            (0xA0, 0x14) => {
                for (i, r) in [31, 29, 30, 16, 17, 18, 19, 20, 21, 22, 23, 28]
                    .into_iter()
                    .enumerate()
                {
                    self.r[r] = self.leer(a + i as u32 * 4, 4);
                }
                self.r[2] = b;
                self.ir(self.r[31]);
                return;
            }
            (0xA0, 0x15 | 0x19) => {
                let fin = if n == 0x15 { self.largo(a) } else { 0 };
                let mide = self.largo(b) + 1;
                self.copiar(a + fin, b, mide);
                sale = a;
            }
            (0xA0, 0x1B) => sale = self.largo(a),
            (0xA0, 0x17) => sale = self.distintos(a, b, u32::MAX),
            (0xA0, 0x18) => sale = self.distintos(a, b, c),
            (0xA0, 0x2A | 0x2C) => {
                self.copiar(a, b, c);
                sale = a;
            }
            (0xA0, 0x27) => self.copiar(b, a, c),
            (0xA0, 0x2B) => {
                self.llenar(a, b as u8, c);
                sale = a;
            }
            (0xA0, 0x28) => self.llenar(a, 0, b),
            (0xA0, 0x0E | 0x0F) => sale = (a as i32).unsigned_abs(),
            (0xA0, 0x2F) => {
                self.azar = self.azar.wrapping_mul(0x41C6_4E6D).wrapping_add(12_345);
                sale = self.azar >> 16 & 0x7FFF;
            }
            (0xA0, 0x30) => self.azar = a,
            (0xA0, 0x33) | (0xB0, 0x00) => sale = self.pedir(a),
            (0xA0, 0x37) => {
                let mide = a.saturating_mul(b);
                sale = self.pedir(mide);
                self.llenar(sale, 0, mide);
            }
            (0xA0, 0x39) => self.monton = (a, a.saturating_add(b)),
            (0xB0, 0x07) => self.repartir(a, b),
            (0xB0, 0x08) => {
                sale = u32::MAX;
                if let Some(i) = self.sucesos.iter().position(|s| !s.abierto) {
                    self.sucesos[i] = Suceso {
                        clase: a,
                        cual: b,
                        modo: c,
                        rutina: d,
                        abierto: true,
                        ..Suceso::default()
                    };
                    sale = 0xF100_0000 | i as u32;
                }
            }
            // Esperar a que pase algo: mientras no pase, se vuelve a preguntar.
            (0xB0, 0x0A) => {
                sale = self.con_suceso(n, a);
                let puesto = self
                    .sucesos
                    .get(a as usize & 0xFFFF)
                    .is_some_and(|s| s.puesto);
                if sale == 0 && puesto && self.guardado.is_none() {
                    self.debe = 0;
                    return;
                }
                sale = 1;
            }
            (0xB0, 0x09..=0x0D) => sale = self.con_suceso(n, a),
            (0xB0, 0x0E) => {
                sale = u32::MAX;
                if let Some(i) = (1..self.hilos.len()).find(|i| self.hilos[*i].is_none()) {
                    let mut e = self.foto(a);
                    (e.r[29], e.r[30], e.r[28], e.r[31]) = (b, b, c, VUELTA);
                    self.hilos[i] = Some(e);
                    sale = 0xFF00_0000 | i as u32;
                }
            }
            (0xB0, 0x0F) => {
                if let Some(h) = self.hilos.get_mut(a as usize & 0xFF) {
                    *h = None;
                }
                sale = 1;
            }
            (0xB0, 0x10) => {
                self.r[2] = 1;
                self.ir(vuelve);
                self.cambiar_de_hilo(a);
                return;
            }
            (0xB0, 0x17) => {
                self.salir_del_aviso();
                return;
            }
            (0xB0, 0x18) => self.gancho = 0,
            (0xB0, 0x19) => self.gancho = a,
            (0xB0, 0x20) => {
                for s in self
                    .sucesos
                    .iter_mut()
                    .filter(|s| s.clase == a && s.cual == b)
                {
                    s.listo = false;
                }
            }
            (0xB0, 0x56 | 0x57) => sale = 0x8000_0200,
            (0xB0, 0x5B) => {}
            (0xC0, 0x02) => {
                if let Some(cadena) = self.cadenas.get(a as usize).copied() {
                    self.poner(b, cadena, 4);
                    self.cadenas[a as usize] = b;
                }
            }
            (0xC0, 0x03) => {
                if let Some(primero) = self.cadenas.get(a as usize).copied() {
                    let sigue = self.leer(b, 4);
                    if primero == b {
                        self.cadenas[a as usize] = sigue;
                    } else {
                        let mut uno = primero;
                        for _ in 0..64 {
                            let otro = self.leer(uno, 4);
                            if otro == b {
                                self.poner(uno, sigue, 4);
                            }
                            if otro == b || otro == 0 {
                                break;
                            }
                            uno = otro;
                        }
                    }
                }
            }
            (0xC0, 0x0A) => {
                if let Some(c) = self.contadores.get_mut(a as usize) {
                    sale = u32::from(std::mem::replace(&mut c.aviso, b != 0));
                }
            }
            _ => {}
        }
        self.r[2] = sale;
        self.ir(vuelve);
    }

    fn con_suceso(&mut self, que: u32, cual: u32) -> u32 {
        let Some(s) = self.sucesos.get_mut(cual as usize & 0xFFFF) else {
            return 0;
        };
        match que {
            0x09 => *s = Suceso::default(),
            0x0A | 0x0B => {
                return u32::from(std::mem::take(&mut s.listo));
            }
            0x0C => (s.puesto, s.listo) = (true, false),
            _ => s.puesto = false,
        }
        1
    }

    fn cambiar_de_hilo(&mut self, a: u32) {
        let otro = a as usize & 0xFF;
        if otro == self.hilo || self.hilos.get(otro).is_none_or(Option::is_none) {
            return;
        }
        self.hilos[self.hilo] = Some(self.foto(self.pc));
        if let Some(e) = self.hilos[otro].take() {
            self.volver_a(&e);
        }
        self.hilo = otro;
    }

    fn largo(&mut self, a: u32) -> u32 {
        (0..0x1_0000)
            .find(|i| self.leer(a.wrapping_add(*i), 1) == 0)
            .unwrap_or(0)
    }

    fn distintos(&mut self, a: u32, b: u32, n: u32) -> u32 {
        for i in 0..n.min(0x1_0000) {
            let (x, y) = (
                self.leer(a.wrapping_add(i), 1),
                self.leer(b.wrapping_add(i), 1),
            );
            if x != y || x == 0 {
                return x.wrapping_sub(y);
            }
        }
        0
    }

    fn copiar(&mut self, a: u32, de: u32, n: u32) {
        let n = n.min(MEMORIA as u32);
        self.gastar(n);
        let orden: Box<dyn Iterator<Item = u32>> = if a > de {
            Box::new((0..n).rev())
        } else {
            Box::new(0..n)
        };
        for i in orden {
            let v = self.leer(de.wrapping_add(i), 1);
            self.poner(a.wrapping_add(i), v, 1);
        }
    }

    fn llenar(&mut self, a: u32, v: u8, n: u32) {
        let n = n.min(MEMORIA as u32);
        self.gastar(n);
        for i in 0..n {
            self.poner(a.wrapping_add(i), u32::from(v), 1);
        }
    }

    fn pedir(&mut self, n: u32) -> u32 {
        let desde = self.monton.0.next_multiple_of(8);
        let hasta = desde.saturating_add(n);
        if hasta > self.monton.1 {
            return 0;
        }
        self.monton.0 = hasta;
        desde
    }

    // El procesador.

    fn instruccion(&mut self) {
        match Self::donde(self.pc) {
            t @ (0xA0 | 0xB0 | 0xC0) => return self.sistema(t),
            0..0x80_0000 => {}
            // Fuera de la memoria no hay programa.
            _ if self.pc != VUELTA => {
                self.colgada = true;
                return;
            }
            _ => return,
        }
        let op = self.palabra(self.pc);
        let aqui = self.pc;
        self.pc = self.sigue;
        self.sigue = self.pc.wrapping_add(4);
        let (s, t, d) = (
            (op >> 21 & 31) as usize,
            (op >> 16 & 31) as usize,
            (op >> 11 & 31) as usize,
        );
        let (rs, rt) = (self.r[s], self.r[t]);
        let corto = op as u16;
        let con_signo = i32::from(corto as i16) as u32;
        let suma = rs.wrapping_add(con_signo);
        let mut salta = None;
        match op >> 26 {
            0 => {
                let cuanto = op >> 6 & 31;
                let v = match op & 63 {
                    0x00 => rt << cuanto,
                    0x02 => rt >> cuanto,
                    0x03 => (rt as i32 >> cuanto) as u32,
                    0x04 => rt << (rs & 31),
                    0x06 => rt >> (rs & 31),
                    0x07 => (rt as i32 >> (rs & 31)) as u32,
                    0x08 => {
                        self.sigue = rs;
                        return self.apuntar_vuelta(aqui, rs);
                    }
                    0x09 => {
                        self.sigue = rs;
                        aqui.wrapping_add(8)
                    }
                    0x0C => {
                        self.llamada_al_sistema();
                        return;
                    }
                    0x0D => return,
                    0x10 => self.hi,
                    0x11 => {
                        self.hi = rs;
                        return;
                    }
                    0x12 => self.lo,
                    0x13 => {
                        self.lo = rs;
                        return;
                    }
                    0x18 | 0x19 => {
                        let v = if op & 1 == 0 {
                            (i64::from(rs as i32) * i64::from(rt as i32)) as u64
                        } else {
                            u64::from(rs) * u64::from(rt)
                        };
                        (self.hi, self.lo) = ((v >> 32) as u32, v as u32);
                        return;
                    }
                    0x1A => {
                        let (a, b) = (rs as i32, rt as i32);
                        (self.lo, self.hi) = if b == 0 {
                            (if a < 0 { 1 } else { u32::MAX }, rs)
                        } else {
                            (a.wrapping_div(b) as u32, a.wrapping_rem(b) as u32)
                        };
                        return;
                    }
                    0x1B => {
                        (self.lo, self.hi) = (
                            rs.checked_div(rt).unwrap_or(u32::MAX),
                            rs.checked_rem(rt).unwrap_or(rs),
                        );
                        return;
                    }
                    0x20 | 0x21 => rs.wrapping_add(rt),
                    0x22 | 0x23 => rs.wrapping_sub(rt),
                    0x24 => rs & rt,
                    0x25 => rs | rt,
                    0x26 => rs ^ rt,
                    0x27 => !(rs | rt),
                    0x2A => u32::from((rs as i32) < rt as i32),
                    0x2B => u32::from(rs < rt),
                    _ => return,
                };
                self.a(d, v);
            }
            1 => {
                if t & 0x1E == 0x10 {
                    self.r[31] = aqui.wrapping_add(8);
                }
                if ((rs as i32) < 0) == (t & 1 == 0) {
                    salta = Some(());
                }
            }
            2 | 3 => {
                if op >> 26 == 3 {
                    self.r[31] = aqui.wrapping_add(8);
                }
                self.sigue = self.pc & 0xF000_0000 | (op & 0x3FF_FFFF) << 2;
                self.apuntar_vuelta(aqui, self.sigue);
            }
            4 if rs == rt => salta = Some(()),
            5 if rs != rt => salta = Some(()),
            6 if rs as i32 <= 0 => salta = Some(()),
            7 if rs as i32 > 0 => salta = Some(()),
            4..=7 => {}
            8 | 9 => self.a(t, suma),
            10 => self.a(t, u32::from((rs as i32) < con_signo as i32)),
            11 => self.a(t, u32::from(rs < con_signo)),
            12 => self.a(t, rs & u32::from(corto)),
            13 => self.a(t, rs | u32::from(corto)),
            14 => self.a(t, rs ^ u32::from(corto)),
            15 => self.a(t, u32::from(corto) << 16),
            16 => match s {
                0 => {
                    let v = match d {
                        12 => self.sr,
                        13 => self.causa | (self.estado & self.mascara).min(1) << 10,
                        _ => 0,
                    };
                    self.a(t, v);
                }
                4 if d == 12 => self.sr = rt,
                4 if d == 13 => self.causa = rt & 0x300,
                16 => self.sr = self.sr & !15 | self.sr >> 2 & 15,
                _ => {}
            },
            0x20 => {
                let v = self.leer(suma, 1);
                self.a(t, i32::from(v as u8 as i8) as u32);
            }
            0x21 => {
                let v = self.leer(suma & !1, 2);
                self.a(t, i32::from(v as u16 as i16) as u32);
            }
            0x23 => {
                let v = self.leer(suma & !3, 4);
                self.a(t, v);
            }
            0x24 => {
                let v = self.leer(suma, 1);
                self.a(t, v);
            }
            0x25 => {
                let v = self.leer(suma & !1, 2);
                self.a(t, v);
            }
            0x22 | 0x26 => {
                let v = self.leer(suma & !3, 4);
                let k = 8 * (suma & 3);
                let v = if op >> 26 == 0x22 {
                    v << (24 - k) | rt & (0x00FF_FFFF_u32 >> k)
                } else {
                    v >> k | rt & !(u32::MAX >> k)
                };
                self.a(t, v);
            }
            0x28 => self.poner(suma, rt, 1),
            0x29 => self.poner(suma & !1, rt, 2),
            0x2B => self.poner(suma & !3, rt, 4),
            0x2A | 0x2E => {
                let v = self.leer(suma & !3, 4);
                let k = 8 * (suma & 3);
                let v = if op >> 26 == 0x2A {
                    rt >> (24 - k) | v & !(u32::MAX >> (24 - k))
                } else {
                    rt << k | v & !(u32::MAX << k)
                };
                self.poner(suma & !3, v, 4);
            }
            _ => {}
        }
        if salta.is_some() {
            self.sigue = self.pc.wrapping_add(con_signo << 2);
            self.apuntar_vuelta(aqui, self.sigue);
        }
    }

    fn a(&mut self, cual: usize, v: u32) {
        if cual != 0 {
            self.r[cual] = v;
        }
    }

    /// Un salto hacia atrás, y no muy lejos, puede ser el de alguien que espera.
    fn apuntar_vuelta(&mut self, desde: u32, hasta: u32) {
        if hasta > desde || desde - hasta > 0x400 || self.vuelta.0 == hasta {
            return;
        }
        self.vuelta = (hasta, 0);
        self.hace = true;
    }

    fn llamada_al_sistema(&mut self) {
        match self.r[4] {
            1 => {
                self.r[2] = self.sr & 1;
                self.sr &= !1;
            }
            2 => self.sr |= 0x401,
            3 => self.cambiar_de_hilo(self.r[5]),
            _ => {}
        }
    }
}
