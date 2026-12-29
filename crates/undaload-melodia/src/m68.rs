//! El procesador 68000, el del Atari ST y el del sonido de la Saturn. Escrito desde el manual de Motorola, instrucción a
//! instrucción y con lo que tarda cada una.

/// La memoria y los chips, tal como los ve el procesador.
pub trait Memoria {
    fn leer8(&mut self, a: u32) -> u8;
    fn leer16(&mut self, a: u32) -> u16;
    fn poner8(&mut self, a: u32, v: u8);
    fn poner16(&mut self, a: u32, v: u16);
}

/// Los avisos de dentro: una instrucción que no existe, una división por cero…
const NO_EXISTE: u32 = 4;
const ENTRE_CERO: u32 = 5;
const FUERA_DE_RANGO: u32 = 6;
const SE_DESBORDA: u32 = 7;
const SIN_PERMISO: u32 = 8;
const LINEA_A: u32 = 10;
const LINEA_F: u32 = 11;

pub struct M68 {
    pub d: [u32; 8],
    pub a: [u32; 8],
    pub pc: u32,
    /// La pila que no se está usando: la del usuario o la del sistema.
    otra_pila: u32,
    x: bool,
    n: bool,
    z: bool,
    v: bool,
    c: bool,
    pub supervisor: bool,
    traza: bool,
    /// Los avisos de este nivel o menos esperan.
    pub nivel: u8,
    /// Se ha parado hasta que llegue un aviso.
    pub parado: bool,
    vueltas: u32,
}

/// De dónde sale o a dónde va un dato.
#[derive(Clone, Copy)]
enum Sitio {
    D(usize),
    A(usize),
    Memoria(u32),
    Suelto(u32),
}

/// Cuánto ocupa un dato.
#[derive(Clone, Copy, PartialEq)]
enum Ancho {
    B,
    W,
    L,
}
use Ancho::{B, L, W};

impl Ancho {
    fn de(n: u16) -> Option<Self> {
        [B, W, L].get(usize::from(n & 3)).copied()
    }

    fn mascara(self) -> u32 {
        match self {
            B => 0xFF,
            W => 0xFFFF,
            L => u32::MAX,
        }
    }

    fn signo(self) -> u32 {
        match self {
            B => 0x80,
            W => 0x8000,
            L => 0x8000_0000,
        }
    }

    fn bytes(self) -> u32 {
        match self {
            B => 1,
            W => 2,
            L => 4,
        }
    }

    fn con_signo(self, v: u32) -> u32 {
        match self {
            B => v as u8 as i8 as u32,
            W => v as u16 as i16 as u32,
            L => v,
        }
    }
}

impl M68 {
    pub fn nuevo() -> Self {
        Self {
            d: [0; 8],
            a: [0; 8],
            pc: 0,
            otra_pila: 0,
            x: false,
            n: false,
            z: false,
            v: false,
            c: false,
            supervisor: true,
            traza: false,
            nivel: 7,
            parado: false,
            vueltas: 0,
        }
    }

    fn marcas(&self) -> u16 {
        [self.c, self.v, self.z, self.n, self.x]
            .iter()
            .enumerate()
            .fold(0, |s, (i, m)| s | u16::from(*m) << i)
    }

    pub fn estado(&self) -> u16 {
        self.marcas()
            | u16::from(self.nivel) << 8
            | u16::from(self.supervisor) << 13
            | u16::from(self.traza) << 15
    }

    fn poner_marcas(&mut self, v: u16) {
        [self.c, self.v, self.z, self.n, self.x] = [0, 1, 2, 3, 4].map(|i| v >> i & 1 != 0);
    }

    pub fn poner_estado(&mut self, v: u16) {
        self.poner_marcas(v);
        self.nivel = (v >> 8 & 7) as u8;
        self.traza = v & 0x8000 != 0;
        let s = v & 0x2000 != 0;
        if s != self.supervisor {
            std::mem::swap(&mut self.a[7], &mut self.otra_pila);
            self.supervisor = s;
        }
    }

    fn sigue(&mut self, m: &mut impl Memoria) -> u16 {
        let v = m.leer16(self.pc);
        self.pc = self.pc.wrapping_add(2);
        v
    }

    fn sigue_largo(&mut self, m: &mut impl Memoria) -> u32 {
        u32::from(self.sigue(m)) << 16 | u32::from(self.sigue(m))
    }

    fn leer(m: &mut impl Memoria, a: u32, n: Ancho) -> u32 {
        match n {
            B => m.leer8(a).into(),
            W => m.leer16(a).into(),
            L => u32::from(m.leer16(a)) << 16 | u32::from(m.leer16(a.wrapping_add(2))),
        }
    }

    fn poner(m: &mut impl Memoria, a: u32, v: u32, n: Ancho) {
        match n {
            B => m.poner8(a, v as u8),
            W => m.poner16(a, v as u16),
            L => {
                m.poner16(a, (v >> 16) as u16);
                m.poner16(a.wrapping_add(2), v as u16);
            }
        }
    }

    pub fn apilar(&mut self, m: &mut impl Memoria, v: u32) {
        self.a[7] = self.a[7].wrapping_sub(4);
        Self::poner(m, self.a[7], v, L);
    }

    fn apilar16(&mut self, m: &mut impl Memoria, v: u16) {
        self.a[7] = self.a[7].wrapping_sub(2);
        m.poner16(self.a[7], v);
    }

    fn sacar(&mut self, m: &mut impl Memoria) -> u32 {
        let v = Self::leer(m, self.a[7], L);
        self.a[7] = self.a[7].wrapping_add(4);
        v
    }

    fn sacar16(&mut self, m: &mut impl Memoria) -> u16 {
        let v = m.leer16(self.a[7]);
        self.a[7] = self.a[7].wrapping_add(2);
        v
    }

    fn avisar(&mut self, m: &mut impl Memoria, cual: u32, vueltas: u32) {
        let estado = self.estado();
        if !self.supervisor {
            std::mem::swap(&mut self.a[7], &mut self.otra_pila);
            self.supervisor = true;
        }
        self.traza = false;
        self.apilar(m, self.pc);
        self.apilar16(m, estado);
        self.pc = Self::leer(m, cual * 4, L);
        self.vueltas += vueltas;
    }

    /// Atiende un aviso de fuera, si su nivel pasa. Dice si lo ha hecho.
    pub fn aviso(&mut self, m: &mut impl Memoria, nivel: u8, cual: u32) -> bool {
        if nivel <= self.nivel && nivel < 7 {
            return false;
        }
        self.parado = false;
        self.avisar(m, cual, 44);
        self.nivel = nivel;
        true
    }

    /// Una instrucción. Dice lo que ha tardado.
    pub fn paso(&mut self, m: &mut impl Memoria) -> u32 {
        if self.parado {
            return 4;
        }
        self.vueltas = 0;
        let desde = self.pc;
        let op = self.sigue(m);
        if self.hacer(m, op).is_none() {
            self.pc = desde;
            let cual = match op >> 12 {
                10 => LINEA_A,
                15 => LINEA_F,
                _ => NO_EXISTE,
            };
            self.avisar(m, cual, 34);
        }
        self.vueltas
    }

    fn sin_permiso(&mut self, m: &mut impl Memoria) -> Option<()> {
        self.pc = self.pc.wrapping_sub(2);
        self.avisar(m, SIN_PERMISO, 34);
        Some(())
    }

    /// Dónde está el dato que dice una instrucción, y lo que se tarda en llegar a él.
    fn sitio(&mut self, m: &mut impl Memoria, ea: u16, n: Ancho) -> Option<Sitio> {
        let r = usize::from(ea & 7);
        let largo = u32::from(n == L) * 4;
        // La pila va siempre de dos en dos.
        let paso = if n == B && r == 7 { 2 } else { n.bytes() };
        let (a, tarda) = match ea >> 3 & 7 {
            0 => return Some(Sitio::D(r)),
            1 => return (n != B).then_some(Sitio::A(r)),
            2 => (self.a[r], 4),
            3 => {
                let a = self.a[r];
                self.a[r] = a.wrapping_add(paso);
                (a, 4)
            }
            4 => {
                self.a[r] = self.a[r].wrapping_sub(paso);
                (self.a[r], 6)
            }
            5 => (self.a[r].wrapping_add(W.con_signo(self.sigue(m).into())), 8),
            6 => (self.con_indice(m, self.a[r]), 10),
            _ => match r {
                0 => (W.con_signo(self.sigue(m).into()), 8),
                1 => (self.sigue_largo(m), 12),
                2 => {
                    let pc = self.pc;
                    (pc.wrapping_add(W.con_signo(self.sigue(m).into())), 8)
                }
                3 => (self.con_indice(m, self.pc), 10),
                4 => {
                    self.vueltas += 4 + largo;
                    let v = match n {
                        L => self.sigue_largo(m),
                        _ => u32::from(self.sigue(m)) & n.mascara(),
                    };
                    return Some(Sitio::Suelto(v));
                }
                _ => return None,
            },
        };
        self.vueltas += tarda + largo;
        Some(Sitio::Memoria(a))
    }

    fn con_indice(&mut self, m: &mut impl Memoria, base: u32) -> u32 {
        let x = self.sigue(m);
        let r = usize::from(x >> 12 & 7);
        let i = if x & 0x8000 != 0 {
            self.a[r]
        } else {
            self.d[r]
        };
        let i = if x & 0x800 != 0 { i } else { W.con_signo(i) };
        base.wrapping_add(i).wrapping_add(B.con_signo(x.into()))
    }

    fn de(&mut self, m: &mut impl Memoria, s: Sitio, n: Ancho) -> u32 {
        match s {
            Sitio::D(r) => self.d[r] & n.mascara(),
            Sitio::A(r) => self.a[r] & n.mascara(),
            Sitio::Memoria(a) => Self::leer(m, a, n),
            Sitio::Suelto(v) => v,
        }
    }

    fn a_sitio(&mut self, m: &mut impl Memoria, s: Sitio, v: u32, n: Ancho) {
        match s {
            Sitio::D(r) => self.d[r] = self.d[r] & !n.mascara() | v & n.mascara(),
            Sitio::A(r) => self.a[r] = n.con_signo(v),
            Sitio::Memoria(a) => Self::poner(m, a, v, n),
            Sitio::Suelto(_) => {}
        }
    }

    /// Un sitio en el que se puede escribir y que no es un registro de direcciones.
    fn cambiable(ea: u16) -> bool {
        ea >> 3 & 7 != 1 && ea & 0x3F < 0x3A
    }

    /// Una dirección de memoria que no se mueve al leerla.
    fn de_control(ea: u16) -> bool {
        matches!(ea >> 3 & 7, 2 | 5 | 6) || (0x38..0x3C).contains(&(ea & 0x3F))
    }

    // Las cuentas.

    fn signo_y_cero(&mut self, v: u32, n: Ancho) {
        self.n = v & n.signo() != 0;
        self.z = v & n.mascara() == 0;
    }

    fn logica(&mut self, v: u32, n: Ancho) -> u32 {
        self.signo_y_cero(v, n);
        (self.v, self.c) = (false, false);
        v & n.mascara()
    }

    fn sumar(&mut self, a: u32, b: u32, n: Ancho, lleva: bool) -> u32 {
        let r = a.wrapping_add(b).wrapping_add(lleva.into()) & n.mascara();
        self.c = ((a & b) | ((a | b) & !r)) & n.signo() != 0;
        self.v = (a ^ r) & (b ^ r) & n.signo() != 0;
        self.x = self.c;
        r
    }

    /// `b` menos `a`.
    fn restar(&mut self, a: u32, b: u32, n: Ancho, lleva: bool) -> u32 {
        let r = b.wrapping_sub(a).wrapping_sub(lleva.into()) & n.mascara();
        self.c = ((a & !b) | (r & !b) | (a & r)) & n.signo() != 0;
        self.v = (a ^ b) & (r ^ b) & n.signo() != 0;
        r
    }

    fn sumar_y_marcar(&mut self, a: u32, b: u32, n: Ancho) -> u32 {
        let r = self.sumar(a, b, n, false);
        self.signo_y_cero(r, n);
        r
    }

    fn restar_y_marcar(&mut self, a: u32, b: u32, n: Ancho) -> u32 {
        let r = self.restar(a, b, n, false);
        self.x = self.c;
        self.signo_y_cero(r, n);
        r
    }

    fn comparar(&mut self, a: u32, b: u32, n: Ancho) {
        let r = self.restar(a, b, n, false);
        self.signo_y_cero(r, n);
    }

    fn cumple(&self, c: u16) -> bool {
        let si = match c >> 1 & 7 {
            0 => true,
            1 => !self.c && !self.z,
            2 => !self.c,
            3 => !self.z,
            4 => !self.v,
            5 => !self.n,
            6 => self.n == self.v,
            _ => !self.z && self.n == self.v,
        };
        si == (c & 1 == 0)
    }

    fn hacer(&mut self, m: &mut impl Memoria, op: u16) -> Option<()> {
        let (r, r2, ea) = (usize::from(op & 7), usize::from(op >> 9 & 7), op & 0x3F);
        match op >> 12 {
            0 => self.inmediatas(m, op),
            1..=3 => self.mover(m, op),
            4 => self.varias(m, op),
            5 => {
                let Some(n) = Ancho::de(op >> 6) else {
                    return self.segun(m, op);
                };
                let cuanto = if r2 == 0 { 8 } else { r2 as u32 };
                let resta = op & 0x100 != 0;
                if ea >> 3 == 1 {
                    if n == B {
                        return None;
                    }
                    self.vueltas += 8;
                    self.a[r] = if resta {
                        self.a[r].wrapping_sub(cuanto)
                    } else {
                        self.a[r].wrapping_add(cuanto)
                    };
                    return Some(());
                }
                if !Self::cambiable(ea) {
                    return None;
                }
                self.a_un_sitio(m, ea, n, |s, v| {
                    if resta {
                        s.restar_y_marcar(cuanto, v, n)
                    } else {
                        s.sumar_y_marcar(cuanto, v, n)
                    }
                })
            }
            6 => {
                let desde = self.pc;
                let corto = op as u8;
                let c = op >> 8 & 15;
                let hasta = if corto == 0 {
                    W.con_signo(self.sigue(m).into())
                } else {
                    B.con_signo(corto.into())
                };
                if c == 1 {
                    self.apilar(m, self.pc);
                    self.vueltas += 18;
                } else if self.cumple(c) {
                    self.vueltas += 10;
                } else {
                    self.vueltas += if corto == 0 { 12 } else { 8 };
                    return Some(());
                }
                self.pc = desde.wrapping_add(hasta);
                Some(())
            }
            7 => {
                if op & 0x100 != 0 {
                    return None;
                }
                self.d[r2] = self.logica(B.con_signo(op.into()), L);
                self.vueltas += 4;
                Some(())
            }
            8 | 12 => self.multiplicar_y_logicas(m, op),
            9 | 13 => self.sumas(m, op),
            11 => self.comparaciones(m, op),
            14 => self.desplazar(m, op),
            _ => None,
        }
    }

    /// Lee un dato, lo cambia y lo deja donde estaba.
    fn a_un_sitio(
        &mut self,
        m: &mut impl Memoria,
        ea: u16,
        n: Ancho,
        hace: impl FnOnce(&mut Self, u32) -> u32,
    ) -> Option<()> {
        let s = self.sitio(m, ea, n)?;
        self.vueltas += match (s, n) {
            (Sitio::D(_), L) => 8,
            (Sitio::D(_), _) => 4,
            (_, L) => 12,
            _ => 8,
        };
        let v = self.de(m, s, n);
        let v = hace(self, v);
        self.a_sitio(m, s, v, n);
        Some(())
    }

    fn inmediatas(&mut self, m: &mut impl Memoria, op: u16) -> Option<()> {
        let (r2, ea) = (usize::from(op >> 9 & 7), op & 0x3F);
        if op & 0x100 != 0 {
            if ea >> 3 == 1 {
                return self.salteada(m, op);
            }
            return self.un_bit(m, op, self.d[r2]);
        }
        if r2 == 4 {
            let cual = self.sigue(m).into();
            self.vueltas += 4;
            return self.un_bit(m, op, cual);
        }
        let n = Ancho::de(op >> 6)?;
        let v = match n {
            L => self.sigue_largo(m),
            _ => u32::from(self.sigue(m)) & n.mascara(),
        };
        if ea == 0x3C && matches!(r2, 0 | 1 | 5) {
            if n == L {
                return None;
            }
            if n == W && !self.supervisor {
                self.pc = self.pc.wrapping_sub(2);
                return self.sin_permiso(m);
            }
            let ahora = self.estado();
            let v = v as u16;
            let mezcla = match r2 {
                0 => ahora | v,
                1 => ahora & (v | if n == B { 0xFF00 } else { 0 }),
                _ => ahora ^ v,
            };
            if n == B {
                self.poner_marcas(mezcla);
            } else {
                self.poner_estado(mezcla);
            }
            self.vueltas += 20;
            return Some(());
        }
        if !Self::cambiable(ea) {
            return None;
        }
        self.vueltas += if n == L { 8 } else { 4 };
        if r2 == 6 {
            let s = self.sitio(m, ea, n)?;
            self.vueltas += if n == L && matches!(s, Sitio::D(_)) {
                6
            } else {
                4
            };
            let b = self.de(m, s, n);
            self.comparar(v, b, n);
            return Some(());
        }
        if r2 == 7 {
            return None;
        }
        self.a_un_sitio(m, ea, n, |s, b| match r2 {
            0 => s.logica(v | b, n),
            1 => s.logica(v & b, n),
            2 => s.restar_y_marcar(v, b, n),
            3 => s.sumar_y_marcar(v, b, n),
            _ => s.logica(v ^ b, n),
        })
    }

    /// Mirar un bit y, si se pide, cambiarlo.
    fn un_bit(&mut self, m: &mut impl Memoria, op: u16, cual: u32) -> Option<()> {
        let (ea, que) = (op & 0x3F, op >> 6 & 3);
        let solo_mira = que == 0;
        let vale = if solo_mira {
            ea >> 3 != 1 && ea < 0x3C + u16::from(op & 0x100 != 0)
        } else {
            Self::cambiable(ea)
        };
        if !vale {
            return None;
        }
        let n = if ea >> 3 == 0 { L } else { B };
        let s = self.sitio(m, ea, n)?;
        let bit = cual & if n == L { 31 } else { 7 };
        self.vueltas += match (n, que) {
            (L, 0) => 6,
            (L, 2) => 8 + 2 * u32::from(bit > 15),
            (L, _) => 6 + 2 * u32::from(bit > 15),
            (_, 0) => 4 + 2 * u32::from(matches!(s, Sitio::Suelto(_))),
            _ => 8,
        };
        let v = self.de(m, s, n);
        self.z = v >> bit & 1 == 0;
        let v = match que {
            0 => return Some(()),
            1 => v ^ 1 << bit,
            2 => v & !(1 << bit),
            _ => v | 1 << bit,
        };
        self.a_sitio(m, s, v, n);
        Some(())
    }

    /// Un dato repartido en bytes salteados, como lo quieren los chips de ocho bits.
    fn salteada(&mut self, m: &mut impl Memoria, op: u16) -> Option<()> {
        let (r, r2) = (usize::from(op & 7), usize::from(op >> 9 & 7));
        let mut a = self.a[r].wrapping_add(W.con_signo(self.sigue(m).into()));
        let cuantos = if op & 0x40 != 0 { 4 } else { 2 };
        self.vueltas += 8 + 4 * cuantos;
        if op & 0x80 != 0 {
            for i in (0..cuantos).rev() {
                m.poner8(a, (self.d[r2] >> (8 * i)) as u8);
                a = a.wrapping_add(2);
            }
        } else {
            let mut v = 0;
            for _ in 0..cuantos {
                v = v << 8 | u32::from(m.leer8(a));
                a = a.wrapping_add(2);
            }
            self.a_sitio(m, Sitio::D(r2), v, if cuantos == 4 { L } else { W });
        }
        Some(())
    }

    fn mover(&mut self, m: &mut impl Memoria, op: u16) -> Option<()> {
        let n = match op >> 12 {
            1 => B,
            3 => W,
            _ => L,
        };
        let s = self.sitio(m, op & 0x3F, n)?;
        let v = self.de(m, s, n);
        let hasta = (op >> 3 & 0x38) | (op >> 9 & 7);
        self.vueltas += 4;
        if hasta >> 3 == 1 {
            if n == B {
                return None;
            }
            self.a[usize::from(hasta & 7)] = n.con_signo(v);
            return Some(());
        }
        if !Self::cambiable(hasta) {
            return None;
        }
        self.logica(v, n);
        let antes = self.vueltas;
        let s = self.sitio(m, hasta, n)?;
        // Al escribir, restar antes no cuesta más.
        if hasta >> 3 == 4 {
            self.vueltas = antes + if n == L { 8 } else { 4 };
        }
        self.a_sitio(m, s, v, n);
        Some(())
    }

    fn varias(&mut self, m: &mut impl Memoria, op: u16) -> Option<()> {
        let (r, r2, ea) = (usize::from(op & 7), usize::from(op >> 9 & 7), op & 0x3F);
        match op {
            0x4AFC => return None,
            0x4E70 => {
                if !self.supervisor {
                    return self.sin_permiso(m);
                }
                self.vueltas += 132;
                return Some(());
            }
            0x4E71 => {
                self.vueltas += 4;
                return Some(());
            }
            0x4E72 => {
                if !self.supervisor {
                    return self.sin_permiso(m);
                }
                let v = self.sigue(m);
                self.poner_estado(v);
                self.parado = true;
                self.vueltas += 4;
                return Some(());
            }
            0x4E73 | 0x4E77 => {
                if op == 0x4E73 && !self.supervisor {
                    return self.sin_permiso(m);
                }
                let estado = self.sacar16(m);
                self.pc = self.sacar(m);
                if op == 0x4E73 {
                    self.poner_estado(estado);
                } else {
                    self.poner_marcas(estado);
                }
                self.vueltas += 20;
                return Some(());
            }
            0x4E75 => {
                self.pc = self.sacar(m);
                self.vueltas += 16;
                return Some(());
            }
            0x4E76 => {
                self.vueltas += 4;
                if self.v {
                    self.vueltas -= 4;
                    self.avisar(m, SE_DESBORDA, 34);
                }
                return Some(());
            }
            _ => {}
        }
        if op & 0x1C0 == 0x1C0 {
            // La dirección, sin leer lo que hay.
            if !Self::de_control(ea) {
                return None;
            }
            self.a[r2] = self.direccion(m, ea, [4, 8, 12, 8, 12])?;
            return Some(());
        }
        if op & 0x1C0 == 0x180 {
            let s = self.sitio(m, ea, W)?;
            if matches!(s, Sitio::A(_)) {
                return None;
            }
            let tope = self.de(m, s, W) as i16;
            let v = self.d[r2] as i16;
            self.z = v == 0;
            (self.v, self.c) = (false, false);
            self.vueltas += 10;
            if v < 0 || v > tope {
                self.n = v < 0;
                self.vueltas -= 10;
                let pronto = v > tope || tope.checked_sub(v).is_none();
                self.avisar(m, FUERA_DE_RANGO, if pronto { 38 } else { 40 });
            }
            return Some(());
        }
        match op >> 6 & 0x3F {
            0x03 => {
                if !Self::cambiable(ea) {
                    return None;
                }
                let s = self.sitio(m, ea, W)?;
                self.vueltas += if matches!(s, Sitio::D(_)) { 6 } else { 8 };
                let v = self.estado();
                self.de(m, s, W);
                self.a_sitio(m, s, v.into(), W);
            }
            0x13 | 0x1B => {
                if ea >> 3 == 1 {
                    return None;
                }
                let todo = op >> 6 & 0x3F == 0x1B;
                if todo && !self.supervisor {
                    return self.sin_permiso(m);
                }
                let s = self.sitio(m, ea, W)?;
                self.vueltas += 12;
                let v = self.de(m, s, W) as u16;
                if todo {
                    self.poner_estado(v);
                } else {
                    self.poner_marcas(v);
                }
            }
            0x00..=0x02 | 0x08..=0x0A | 0x10..=0x12 | 0x18..=0x1A => {
                if !Self::cambiable(ea) {
                    return None;
                }
                let n = Ancho::de(op >> 6)?;
                let que = op >> 9 & 3;
                self.a_un_sitio(m, ea, n, |s, v| match que {
                    0 => {
                        let antes = s.z;
                        let r = s.restar(v, 0, n, s.x);
                        s.x = s.c;
                        s.signo_y_cero(r, n);
                        s.z &= antes;
                        r
                    }
                    1 => s.logica(0, n),
                    2 => s.restar_y_marcar(v, 0, n),
                    _ => s.logica(!v, n),
                })?;
                if ea >> 3 == 0 && n == L {
                    self.vueltas -= 2;
                }
            }
            0x20 => {
                if !Self::cambiable(ea) {
                    return None;
                }
                let s = self.sitio(m, ea, B)?;
                self.vueltas += if matches!(s, Sitio::D(_)) { 6 } else { 8 };
                let v = self.de(m, s, B);
                let v = self.restar_decimal(v, 0);
                self.a_sitio(m, s, v, B);
            }
            0x21 if ea >> 3 == 0 => {
                self.d[r] = self.logica(self.d[r].rotate_left(16), L);
                self.vueltas += 4;
            }
            0x21 => {
                if !Self::de_control(ea) {
                    return None;
                }
                let a = self.direccion(m, ea, [12, 16, 20, 16, 20])?;
                self.apilar(m, a);
            }
            0x22 | 0x23 if ea >> 3 == 0 => {
                if op & 0x40 == 0 {
                    let v = self.logica(B.con_signo(self.d[r]), W);
                    self.a_sitio(m, Sitio::D(r), v, W);
                } else {
                    self.d[r] = self.logica(W.con_signo(self.d[r]), L);
                }
                self.vueltas += 4;
            }
            0x22 | 0x23 | 0x32 | 0x33 => return self.varios_registros(m, op),
            0x28..=0x2A => {
                if ea >> 3 == 1 || ea >= 0x3A {
                    return None;
                }
                let n = Ancho::de(op >> 6)?;
                let s = self.sitio(m, ea, n)?;
                let v = self.de(m, s, n);
                self.logica(v, n);
                self.vueltas += 4;
            }
            0x2B => {
                if !Self::cambiable(ea) {
                    return None;
                }
                let s = self.sitio(m, ea, B)?;
                self.vueltas += if matches!(s, Sitio::D(_)) { 4 } else { 10 };
                let v = self.de(m, s, B);
                self.logica(v, B);
                self.a_sitio(m, s, v | 0x80, B);
            }
            0x39 => return self.con_la_pila(m, op),
            0x3A | 0x3B => {
                if !Self::de_control(ea) {
                    return None;
                }
                let llama = op & 0x40 == 0;
                let tarda = if llama {
                    [16, 18, 22, 18, 20]
                } else {
                    [8, 10, 14, 10, 12]
                };
                let a = self.direccion(m, ea, tarda)?;
                if llama {
                    self.apilar(m, self.pc);
                }
                self.pc = a;
            }
            _ => return None,
        }
        Some(())
    }

    /// Una dirección sin leer lo que hay en ella. Tarda, por orden: sin más, con distancia, con índice, corta y larga.
    fn direccion(&mut self, m: &mut impl Memoria, ea: u16, tarda: [u32; 5]) -> Option<u32> {
        let antes = self.vueltas;
        let Sitio::Memoria(a) = self.sitio(m, ea, W)? else {
            return None;
        };
        let cual = match ea {
            0x38 => 3,
            0x39 => 4,
            0x3A => 1,
            0x3B => 2,
            _ => [0, 0, 0, 0, 0, 1, 2, 0][usize::from(ea >> 3)],
        };
        self.vueltas = antes + tarda[cual];
        Some(a)
    }

    fn con_la_pila(&mut self, m: &mut impl Memoria, op: u16) -> Option<()> {
        let r = usize::from(op & 7);
        match op >> 3 & 7 {
            0 | 1 => self.avisar(m, 32 + u32::from(op & 15), 34),
            2 => {
                self.apilar(m, self.a[r]);
                self.a[r] = self.a[7];
                let n = W.con_signo(self.sigue(m).into());
                self.a[7] = self.a[7].wrapping_add(n);
                self.vueltas += 16;
            }
            3 => {
                self.a[7] = self.a[r];
                self.a[r] = self.sacar(m);
                self.vueltas += 12;
            }
            4 | 5 => {
                if !self.supervisor {
                    return self.sin_permiso(m);
                }
                if op & 8 == 0 {
                    self.otra_pila = self.a[r];
                } else {
                    self.a[r] = self.otra_pila;
                }
                self.vueltas += 4;
            }
            _ => return None,
        }
        Some(())
    }

    fn varios_registros(&mut self, m: &mut impl Memoria, op: u16) -> Option<()> {
        let ea = op & 0x3F;
        let (n, saca) = (if op & 0x40 != 0 { L } else { W }, op & 0x400 != 0);
        let (modo, r) = (ea >> 3, usize::from(ea & 7));
        let vale = Self::de_control(ea) && (saca || ea < 0x3A) || modo == if saca { 3 } else { 4 };
        if !vale {
            return None;
        }
        let cuales = self.sigue(m);
        let cada = if n == L { 8 } else { 4 };
        self.vueltas += cuales.count_ones() * cada;
        if modo == 4 {
            self.vueltas += 8;
            let mut a = self.a[r];
            let antes = a;
            for i in (0..16).filter(|i| cuales >> i & 1 != 0) {
                a = a.wrapping_sub(n.bytes());
                let cual = 15 - i;
                let v = if cual < 8 {
                    self.d[cual]
                } else if cual - 8 == r {
                    antes
                } else {
                    self.a[cual - 8]
                };
                Self::poner(m, a, v, n);
            }
            self.a[r] = a;
            return Some(());
        }
        let mut a = if modo == 3 {
            self.vueltas += 12;
            self.a[r]
        } else {
            let mas = if saca { 4 } else { 0 };
            self.vueltas += mas;
            self.direccion(m, ea, [8, 12, 14, 12, 16])?
        };
        for i in (0..16).filter(|i| cuales >> i & 1 != 0) {
            let suyo = if i < 8 {
                &mut self.d[i]
            } else {
                &mut self.a[i - 8]
            };
            if saca {
                *suyo = n.con_signo(Self::leer(m, a, n));
            } else {
                let v = *suyo;
                Self::poner(m, a, v, n);
            }
            a = a.wrapping_add(n.bytes());
        }
        if modo == 3 {
            self.a[r] = a;
        }
        Some(())
    }

    /// Poner un byte, o dar una vuelta más, según cómo hayan ido las cuentas.
    fn segun(&mut self, m: &mut impl Memoria, op: u16) -> Option<()> {
        let (ea, si) = (op & 0x3F, self.cumple(op >> 8 & 15));
        if ea >> 3 == 1 {
            let r = usize::from(op & 7);
            let desde = self.pc;
            let hasta = W.con_signo(self.sigue(m).into());
            if si {
                self.vueltas += 12;
                return Some(());
            }
            let queda = (self.d[r] as u16).wrapping_sub(1);
            self.d[r] = self.d[r] & 0xFFFF_0000 | u32::from(queda);
            if queda == 0xFFFF {
                self.vueltas += 14;
            } else {
                self.vueltas += 10;
                self.pc = desde.wrapping_add(hasta);
            }
            return Some(());
        }
        if !Self::cambiable(ea) {
            return None;
        }
        let s = self.sitio(m, ea, B)?;
        self.vueltas += match s {
            Sitio::D(_) => 4 + 2 * u32::from(si),
            _ => 8,
        };
        self.de(m, s, B);
        self.a_sitio(m, s, if si { 0xFF } else { 0 }, B);
        Some(())
    }

    fn sumas(&mut self, m: &mut impl Memoria, op: u16) -> Option<()> {
        let (r2, ea, suma) = (usize::from(op >> 9 & 7), op & 0x3F, op >> 12 == 13);
        let Some(n) = Ancho::de(op >> 6) else {
            let n = if op & 0x100 != 0 { L } else { W };
            let s = self.sitio(m, ea, n)?;
            self.vueltas += match (n, s) {
                (L, Sitio::Memoria(_)) => 6,
                _ => 8,
            };
            let v = self.de(m, s, n);
            let v = n.con_signo(v);
            self.a[r2] = if suma {
                self.a[r2].wrapping_add(v)
            } else {
                self.a[r2].wrapping_sub(v)
            };
            return Some(());
        };
        if op & 0x100 == 0 {
            let s = self.sitio(m, ea, n)?;
            self.tarda_a_registro(s, n);
            let v = self.de(m, s, n);
            let b = self.d[r2] & n.mascara();
            let v = if suma {
                self.sumar_y_marcar(v, b, n)
            } else {
                self.restar_y_marcar(v, b, n)
            };
            self.a_sitio(m, Sitio::D(r2), v, n);
            return Some(());
        }
        if ea >> 3 > 1 {
            if !Self::cambiable(ea) {
                return None;
            }
            let v = self.d[r2] & n.mascara();
            return self.a_un_sitio(m, ea, n, |s, b| {
                if suma {
                    s.sumar_y_marcar(v, b, n)
                } else {
                    s.restar_y_marcar(v, b, n)
                }
            });
        }
        // Con lo que se llevaba: el cero solo se quita.
        self.con_lo_que_lleva(m, op, n, |s, a, b| {
            let antes = s.z;
            let v = if suma {
                s.sumar(a, b, n, s.x)
            } else {
                let v = s.restar(a, b, n, s.x);
                s.x = s.c;
                v
            };
            s.signo_y_cero(v, n);
            s.z &= antes;
            v
        })
    }

    fn con_lo_que_lleva(
        &mut self,
        m: &mut impl Memoria,
        op: u16,
        n: Ancho,
        hace: impl FnOnce(&mut Self, u32, u32) -> u32,
    ) -> Option<()> {
        let (r, r2) = (op & 7, op >> 9 & 7);
        let de_memoria = op & 8 != 0;
        let modo = if de_memoria { 0x20 } else { 0 };
        let antes = self.vueltas;
        let s = self.sitio(m, modo | r, n)?;
        let a = self.de(m, s, n);
        let s = self.sitio(m, modo | r2, n)?;
        let b = self.de(m, s, n);
        self.vueltas = antes
            + match (de_memoria, n) {
                (false, L) => 8,
                (false, _) => 4,
                (true, L) => 30,
                (true, _) => 18,
            };
        let v = hace(self, a, b);
        self.a_sitio(m, s, v, n);
        Some(())
    }

    fn tarda_a_registro(&mut self, s: Sitio, n: Ancho) {
        self.vueltas += match (n, s) {
            (L, Sitio::Memoria(_)) => 6,
            (L, _) => 8,
            _ => 4,
        };
    }

    fn comparaciones(&mut self, m: &mut impl Memoria, op: u16) -> Option<()> {
        let (r, r2, ea) = (op & 7, usize::from(op >> 9 & 7), op & 0x3F);
        let Some(n) = Ancho::de(op >> 6) else {
            let n = if op & 0x100 != 0 { L } else { W };
            let s = self.sitio(m, ea, n)?;
            self.vueltas += 6;
            let v = self.de(m, s, n);
            self.comparar(n.con_signo(v), self.a[r2], L);
            return Some(());
        };
        if op & 0x100 == 0 {
            let s = self.sitio(m, ea, n)?;
            self.vueltas += if n == L { 6 } else { 4 };
            let v = self.de(m, s, n);
            self.comparar(v, self.d[r2] & n.mascara(), n);
            return Some(());
        }
        if ea >> 3 == 1 {
            let s = self.sitio(m, 0x18 | r, n)?;
            let a = self.de(m, s, n);
            let s = self.sitio(m, 0x18 | r2 as u16, n)?;
            let b = self.de(m, s, n);
            self.vueltas += 4;
            self.comparar(a, b, n);
            return Some(());
        }
        if !Self::cambiable(ea) {
            return None;
        }
        let v = self.d[r2];
        self.a_un_sitio(m, ea, n, |s, b| s.logica(v ^ b, n))
    }

    fn multiplicar_y_logicas(&mut self, m: &mut impl Memoria, op: u16) -> Option<()> {
        let (r, r2, ea) = (usize::from(op & 7), usize::from(op >> 9 & 7), op & 0x3F);
        let es_y = op >> 12 == 12;
        let Some(n) = Ancho::de(op >> 6) else {
            if ea >> 3 == 1 {
                return None;
            }
            let s = self.sitio(m, ea, W)?;
            let v = self.de(m, s, W) as u16;
            let con_signo = op & 0x100 != 0;
            if es_y {
                self.multiplicar(r2, v, con_signo);
            } else {
                self.dividir(m, r2, v, con_signo);
            }
            return Some(());
        };
        if op & 0x100 == 0 {
            if ea >> 3 == 1 {
                return None;
            }
            let s = self.sitio(m, ea, n)?;
            self.tarda_a_registro(s, n);
            let v = self.de(m, s, n);
            let b = self.d[r2];
            let v = self.logica(if es_y { v & b } else { v | b }, n);
            self.a_sitio(m, Sitio::D(r2), v, n);
            return Some(());
        }
        if ea >> 3 > 1 {
            if !Self::cambiable(ea) {
                return None;
            }
            let v = self.d[r2];
            return self.a_un_sitio(m, ea, n, |s, b| {
                s.logica(if es_y { v & b } else { v | b }, n)
            });
        }
        if n == B {
            self.con_lo_que_lleva(m, op, B, |s, a, b| {
                if es_y {
                    s.sumar_decimal(a, b)
                } else {
                    s.restar_decimal(a, b)
                }
            })?;
            // Uno a uno cuesta algo más que en binario.
            self.vueltas += if op & 8 == 0 { 2 } else { 0 };
            return Some(());
        }
        if !es_y {
            return None;
        }
        // Cambiar dos registros.
        self.vueltas += 6;
        match op >> 3 & 0x1F {
            0x08 => self.d.swap(r2, r),
            0x09 => self.a.swap(r2, r),
            0x11 => std::mem::swap(&mut self.d[r2], &mut self.a[r]),
            _ => return None,
        }
        Some(())
    }

    fn sumar_decimal(&mut self, a: u32, b: u32) -> u32 {
        let lleva = u32::from(self.x);
        let bajo = (a & 15) + (b & 15) + lleva;
        let entero = a + b + lleva;
        let mut v = entero;
        if bajo > 9 {
            v += 6;
        }
        self.c = v > 0x9F;
        if self.c {
            v += 0x60;
        }
        self.x = self.c;
        self.v = !entero & v & 0x80 != 0;
        self.n = v & 0x80 != 0;
        self.z &= v & 0xFF == 0;
        v & 0xFF
    }

    /// `b` menos `a`, en decimal.
    fn restar_decimal(&mut self, a: u32, b: u32) -> u32 {
        let lleva = u32::from(self.x);
        let entero = b.wrapping_sub(a).wrapping_sub(lleva);
        let mut v = entero;
        let bajo = (b & 15).wrapping_sub(a & 15).wrapping_sub(lleva);
        let ajusta = if bajo > 15 { 6 } else { 0 };
        v = v.wrapping_sub(ajusta);
        if entero > 0xFF {
            v = v.wrapping_sub(0x60);
        }
        self.c = b.wrapping_sub(a).wrapping_sub(lleva).wrapping_sub(ajusta) > 0xFF;
        self.x = self.c;
        self.v = entero & !v & 0x80 != 0;
        self.n = v & 0x80 != 0;
        self.z &= v & 0xFF == 0;
        v & 0xFF
    }

    fn multiplicar(&mut self, r: usize, v: u16, con_signo: bool) {
        let a = self.d[r] as u16;
        let (p, unos) = if con_signo {
            let p = i32::from(a as i16) * i32::from(v as i16);
            // Cuenta los cambios de bit, no los unos.
            (p as u32, (v ^ v << 1).count_ones())
        } else {
            (u32::from(a) * u32::from(v), v.count_ones())
        };
        self.d[r] = self.logica(p, L);
        self.vueltas += 38 + 2 * unos;
    }

    fn dividir(&mut self, m: &mut impl Memoria, r: usize, v: u16, con_signo: bool) {
        self.c = false;
        if v == 0 {
            (self.n, self.z, self.v) = (false, false, false);
            self.avisar(m, ENTRE_CERO, 38);
            return;
        }
        let a = self.d[r];
        let (cociente, resto, cabe) = if con_signo {
            let (a, b) = (a as i32, i32::from(v as i16));
            let (q, r) = (a.wrapping_div(b), a.wrapping_rem(b));
            (
                q as u32,
                r as u32,
                i16::try_from(q).is_ok() && a != i32::MIN,
            )
        } else {
            let b = u32::from(v);
            (a / b, a % b, a / b < 0x1_0000)
        };
        self.vueltas += if con_signo {
            tarda_con_signo(a as i32, v as i16)
        } else {
            tarda_sin_signo(a, v)
        };
        if cabe {
            self.signo_y_cero(cociente, W);
            self.v = false;
            self.d[r] = resto << 16 | cociente & 0xFFFF;
        } else {
            (self.v, self.n, self.z) = (true, true, false);
        }
    }

    fn desplazar(&mut self, m: &mut impl Memoria, op: u16) -> Option<()> {
        let izquierda = op & 0x100 != 0;
        let Some(n) = Ancho::de(op >> 6) else {
            let ea = op & 0x3F;
            if !Self::cambiable(ea) || ea >> 3 == 0 || op & 0x800 != 0 {
                return None;
            }
            let s = self.sitio(m, ea, W)?;
            self.vueltas += 8;
            let v = self.de(m, s, W);
            let v = self.mover_bits(op >> 9 & 3, izquierda, v, 1, W);
            self.a_sitio(m, s, v, W);
            return Some(());
        };
        let (r, r2) = (usize::from(op & 7), usize::from(op >> 9 & 7));
        let cuanto = match (op & 0x20 != 0, r2) {
            (true, _) => self.d[r2] & 63,
            (false, 0) => 8,
            (false, c) => c as u32,
        };
        self.vueltas += if n == L { 8 } else { 6 } + 2 * cuanto;
        let v = self.mover_bits(op >> 3 & 3, izquierda, self.d[r] & n.mascara(), cuanto, n);
        self.a_sitio(m, Sitio::D(r), v, n);
        Some(())
    }

    /// Aritmético, lógico, girando con la marca o girando sin más.
    fn mover_bits(&mut self, que: u16, izquierda: bool, v: u32, cuanto: u32, n: Ancho) -> u32 {
        let (signo, mascara) = (n.signo(), n.mascara());
        let mut v = v;
        // Si no se mueve nada, los que giran con la marca la copian y los demás la quitan.
        self.c = que == 2 && self.x;
        self.v = false;
        for _ in 0..cuanto {
            let sale = v & if izquierda { signo } else { 1 } != 0;
            let entra = match que {
                0 => !izquierda && v & signo != 0,
                1 => false,
                2 => self.x,
                _ => sale,
            };
            let antes = v;
            v = if izquierda {
                v << 1 & mascara | u32::from(entra)
            } else {
                v >> 1 | if entra { signo } else { 0 }
            };
            self.v |= que == 0 && (antes ^ v) & signo != 0;
            self.c = sale;
            if que != 3 {
                self.x = sale;
            }
        }
        self.signo_y_cero(v, n);
        v
    }
}

/// La división va bit a bit, y lo que tarda depende de los números.
fn tarda_sin_signo(a: u32, b: u16) -> u32 {
    if a >> 16 >= u32::from(b) {
        return 10;
    }
    let mut tarda = 38;
    let (mut a, b) = (a, u32::from(b) << 16);
    for _ in 0..15 {
        let sale = a & 0x8000_0000 != 0;
        a <<= 1;
        if sale {
            a = a.wrapping_sub(b);
        } else {
            tarda += 2;
            if a >= b {
                a -= b;
                tarda -= 1;
            }
        }
    }
    tarda * 2
}

fn tarda_con_signo(a: i32, b: i16) -> u32 {
    let mut tarda = 6 + u32::from(a < 0);
    let (ua, ub) = (a.unsigned_abs(), u32::from(b.unsigned_abs()));
    if ua >> 16 >= ub {
        return (tarda + 2) * 2;
    }
    let mut q = ua / ub;
    tarda += 55;
    if b >= 0 {
        if a >= 0 {
            tarda -= 1;
        } else {
            tarda += 1;
        }
    }
    for _ in 0..15 {
        if q & 0x8000 == 0 {
            tarda += 1;
        }
        q <<= 1;
    }
    tarda * 2
}
