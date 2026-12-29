//! Los procesadores ARM de las portátiles de Nintendo: el ARM7TDMI y, con unas pocas instrucciones más, el ARM946E.
//! Escrito desde el manual de la arquitectura.

/// La memoria y los chips, tal como los ve el procesador. Lo que se pide va siempre en su sitio: de cuatro en cuatro,
/// de dos en dos o suelto.
pub trait Memoria {
    fn leer8(&mut self, a: u32) -> u8;
    fn leer16(&mut self, a: u32) -> u16;
    fn leer32(&mut self, a: u32) -> u32;
    fn poner8(&mut self, a: u32, v: u8);
    fn poner16(&mut self, a: u32, v: u16);
    fn poner32(&mut self, a: u32, v: u32);
    /// Una instrucción.
    fn coger16(&mut self, a: u32) -> u16 {
        self.leer16(a)
    }
    fn coger32(&mut self, a: u32) -> u32 {
        self.leer32(a)
    }
    /// Lo que se le pide al coprocesador, y lo que se le dice.
    fn leer_aparte(&mut self, _que: u32) -> u32 {
        0
    }
    fn poner_aparte(&mut self, _que: u32, _v: u32) {}
}

pub const USUARIO: u32 = 0x10;
pub const RAPIDO: u32 = 0x11;
pub const AVISO: u32 = 0x12;
pub const SUPERVISOR: u32 = 0x13;
pub const ABORTO: u32 = 0x17;
pub const DESCONOCIDA: u32 = 0x1B;
pub const SISTEMA: u32 = 0x1F;

/// No se atienden avisos.
pub const SIN_AVISOS: u32 = 0x80;
/// Las instrucciones cortas.
const CORTAS: u32 = 0x20;

pub struct Arm {
    /// El último va por delante de la instrucción que se ejecuta, como en el de verdad.
    pub r: [u32; 16],
    /// La instrucción siguiente.
    pub pc: u32,
    n: bool,
    z: bool,
    c: bool,
    v: bool,
    saturada: bool,
    /// El modo y lo que se le tapa.
    pub modo: u32,
    /// La pila y la vuelta de cada modo, y el estado que guardó.
    guardados: [[u32; 2]; 6],
    estados: [u32; 6],
    /// Los de más que tiene el modo rápido, y los de los demás mientras está él.
    aparte: [u32; 5],
    /// Es el de la Nintendo DS que lleva los juegos.
    nuevo: bool,
    /// Dónde están las rutinas de los avisos.
    pub base: u32,
    pub parado: bool,
    /// Vueltas que ha gastado sin tocar la memoria.
    pub vueltas: u32,
    /// Ha pedido algo al sistema: qué. Se atiende fuera.
    pub pide: Option<u8>,
}

fn banco(modo: u32) -> usize {
    match modo & 0x1F {
        RAPIDO => 1,
        AVISO => 2,
        SUPERVISOR => 3,
        ABORTO => 4,
        DESCONOCIDA => 5,
        _ => 0,
    }
}

impl Arm {
    pub fn new(nuevo: bool) -> Self {
        Self {
            r: [0; 16],
            pc: 0,
            n: false,
            z: false,
            c: false,
            v: false,
            saturada: false,
            modo: SISTEMA,
            guardados: [[0; 2]; 6],
            estados: [0; 6],
            aparte: [0; 5],
            nuevo,
            base: 0,
            parado: false,
            vueltas: 0,
            pide: None,
        }
    }

    pub fn estado(&self) -> u32 {
        let marcas = [self.saturada, self.v, self.c, self.z, self.n];
        let marcas = marcas.iter().enumerate();
        self.modo | marcas.fold(0, |s, (i, m)| s | u32::from(*m) << (27 + i))
    }

    fn poner_marcas(&mut self, v: u32) {
        [self.saturada, self.v, self.c, self.z, self.n] =
            [27, 28, 29, 30, 31].map(|i| v >> i & 1 != 0);
        self.saturada &= self.nuevo;
    }

    pub fn poner_estado(&mut self, v: u32) {
        self.poner_marcas(v);
        // Los modos llevan siempre este bit.
        let v = v & 0xFF | 0x10;
        let (antes, ahora) = (banco(self.modo), banco(v));
        if antes != ahora {
            self.guardados[antes] = [self.r[13], self.r[14]];
            [self.r[13], self.r[14]] = self.guardados[ahora];
            if antes == 1 || ahora == 1 {
                for i in 0..5 {
                    std::mem::swap(&mut self.r[8 + i], &mut self.aparte[i]);
                }
            }
        }
        self.modo = v;
    }

    pub fn guardado(&self) -> u32 {
        match banco(self.modo) {
            0 => self.estado(),
            b => self.estados[b],
        }
    }

    pub fn poner_guardado(&mut self, v: u32) {
        let b = banco(self.modo);
        if b != 0 {
            self.estados[b] = v;
        }
    }

    pub fn corto(&self) -> bool {
        self.modo & CORTAS != 0
    }

    /// Pasa a otro modo por un aviso y va a su rutina.
    pub fn saltar(&mut self, modo: u32, donde: u32, vuelve: u32) {
        let antes = self.estado();
        self.poner_estado(antes & 0xF800_0040 | modo | SIN_AVISOS);
        self.poner_guardado(antes);
        self.r[14] = vuelve;
        self.pc = self.base + donde;
        self.vueltas += 3;
    }

    /// Atiende un aviso de fuera, si no los tiene tapados.
    pub fn aviso(&mut self) -> bool {
        self.parado = false;
        if self.modo & SIN_AVISOS != 0 {
            return false;
        }
        self.saltar(AVISO, 0x18, self.pc.wrapping_add(4));
        true
    }

    fn cumple(&self, c: u32) -> bool {
        let si = match c >> 1 {
            0 => self.z,
            1 => self.c,
            2 => self.n,
            3 => self.v,
            4 => self.c && !self.z,
            5 => self.n == self.v,
            6 => !self.z && self.n == self.v,
            _ => return c == 14,
        };
        si == (c & 1 == 0)
    }

    /// Va a una dirección que dice también si sigue con instrucciones cortas.
    fn ir(&mut self, a: u32) {
        self.modo = self.modo & !CORTAS | (a & 1) << 5;
        self.pc = if a & 1 != 0 { a & !1 } else { a & !3 };
        self.vueltas += 2;
    }

    fn ir_igual(&mut self, a: u32) {
        self.pc = a & if self.corto() { !1 } else { !3 };
        self.vueltas += 2;
    }

    pub fn paso(&mut self, m: &mut impl Memoria) {
        if self.corto() {
            let op = m.coger16(self.pc);
            self.r[15] = self.pc.wrapping_add(4);
            self.pc = self.pc.wrapping_add(2);
            self.corta(m, op.into());
        } else {
            let op = m.coger32(self.pc);
            self.r[15] = self.pc.wrapping_add(8);
            self.pc = self.pc.wrapping_add(4);
            if self.cumple(op >> 28) {
                self.larga(m, op);
            } else if op >> 28 == 15 && self.nuevo {
                self.sin_condicion(op);
            }
        }
    }

    fn no_existe(&mut self) {
        self.saltar(DESCONOCIDA, 4, self.pc);
    }

    fn al_sistema(&mut self, cual: u32) {
        self.pide = Some(cual as u8);
    }

    // Las cuentas.

    fn signo_y_cero(&mut self, v: u32) {
        (self.n, self.z) = (v >> 31 != 0, v == 0);
    }

    fn sumar(&mut self, a: u32, b: u32, lleva: bool, marca: bool) -> u32 {
        let entero = u64::from(a) + u64::from(b) + u64::from(lleva);
        let r = entero as u32;
        if marca {
            self.signo_y_cero(r);
            self.c = entero >> 32 != 0;
            self.v = (a ^ r) & (b ^ r) & 0x8000_0000 != 0;
        }
        r
    }

    fn restar(&mut self, a: u32, b: u32, lleva: bool, marca: bool) -> u32 {
        self.sumar(a, !b, lleva, marca)
    }

    /// Mueve bits. Dice también el último que ha salido. `suelto` es que lo que se mueve lo dice la instrucción: ahí el
    /// cero significa otra cosa.
    fn mover(&self, como: u32, v: u32, n: u32, suelto: bool) -> (u32, bool) {
        if n == 0 && !suelto {
            return (v, self.c);
        }
        match (como, n) {
            (0, 0) => (v, self.c),
            (0, 1..=31) => (v << n, v >> (32 - n) & 1 != 0),
            (0, 32) => (0, v & 1 != 0),
            (0, _) => (0, false),
            (1, 0 | 32) => (0, v >> 31 != 0),
            (1, 1..=31) => (v >> n, v >> (n - 1) & 1 != 0),
            (1, _) => (0, false),
            (2, 1..=31) => ((v as i32 >> n) as u32, v >> (n - 1) & 1 != 0),
            (2, _) => ((v as i32 >> 31) as u32, v >> 31 != 0),
            // Girar cero es girar uno pasando por la marca.
            (_, 0) => (v >> 1 | u32::from(self.c) << 31, v & 1 != 0),
            _ => {
                let r = v.rotate_right(n & 31);
                (r, r >> 31 != 0)
            }
        }
    }

    fn cuentas(&mut self, que: u32, a: u32, b: u32, sale: bool, marca: bool) -> Option<u32> {
        let r = match que {
            0 | 8 => a & b,
            1 | 9 => a ^ b,
            2 | 10 => {
                let r = self.restar(a, b, true, marca);
                return (que == 2).then_some(r);
            }
            3 => return Some(self.restar(b, a, true, marca)),
            4 | 11 => {
                let r = self.sumar(a, b, false, marca);
                return (que == 4).then_some(r);
            }
            5 => return Some(self.sumar(a, b, self.c, marca)),
            6 => return Some(self.restar(a, b, self.c, marca)),
            7 => return Some(self.restar(b, a, self.c, marca)),
            12 => a | b,
            13 => b,
            14 => a & !b,
            _ => !b,
        };
        if marca {
            self.signo_y_cero(r);
            self.c = sale;
        }
        (!matches!(que, 8 | 9)).then_some(r)
    }

    // Las instrucciones largas.

    fn larga(&mut self, m: &mut impl Memoria, op: u32) {
        let (rn, rd) = ((op >> 16 & 15) as usize, (op >> 12 & 15) as usize);
        match op >> 25 & 7 {
            0 if op & 0x90 == 0x90 => self.largas_sueltas(m, op),
            0 | 1 => {
                if op & 0x0190_0000 == 0x0100_0000 {
                    return self.de_estado(op);
                }
                let marca = op & 0x10_0000 != 0;
                let mut a = self.r[rn];
                let (b, sale) = if op & 0x200_0000 != 0 {
                    let gira = op >> 7 & 30;
                    let v = (op & 0xFF).rotate_right(gira);
                    (v, if gira == 0 { self.c } else { v >> 31 != 0 })
                } else {
                    let mut v = self.r[(op & 15) as usize];
                    let como = op >> 5 & 3;
                    if op & 0x10 != 0 {
                        // Con lo que se mueve en un registro, el programa va una instrucción más adelante.
                        self.vueltas += 1;
                        if op & 15 == 15 {
                            v = v.wrapping_add(4);
                        }
                        if rn == 15 {
                            a = a.wrapping_add(4);
                        }
                        self.mover(como, v, self.r[(op >> 8 & 15) as usize] & 0xFF, false)
                    } else {
                        self.mover(como, v, op >> 7 & 31, true)
                    }
                };
                let que = op >> 21 & 15;
                let r = self.cuentas(que, a, b, sale, marca && rd != 15 || marca && que >> 2 == 2);
                if rd == 15 && marca {
                    self.poner_estado(self.guardado());
                }
                if let Some(r) = r {
                    if rd == 15 {
                        self.ir_igual(r);
                    } else {
                        self.r[rd] = r;
                    }
                }
            }
            2 | 3 => {
                if op & 0x200_0010 == 0x200_0010 {
                    return self.no_existe();
                }
                let d = if op & 0x200_0000 != 0 {
                    let v = self.r[(op & 15) as usize];
                    self.mover(op >> 5 & 3, v, op >> 7 & 31, true).0
                } else {
                    op & 0xFFF
                };
                let n = if op & 0x40_0000 != 0 { 1 } else { 4 };
                self.un_dato(m, op, rn, rd, d, |s, m, a, lee| {
                    if lee {
                        s.r[rd] = if n == 1 {
                            m.leer8(a).into()
                        } else {
                            girada(m, a)
                        };
                    } else {
                        let v = s.r[rd].wrapping_add(if rd == 15 { 4 } else { 0 });
                        if n == 1 {
                            m.poner8(a, v as u8);
                        } else {
                            m.poner32(a & !3, v);
                        }
                    }
                });
            }
            4 => self.varios_datos(m, op),
            5 => {
                if op & 0x100_0000 != 0 {
                    self.r[14] = self.pc;
                }
                self.ir_igual(self.r[15].wrapping_add(
                    (op << 8) as i32 as u32 >> 6
                        | if op & 0x80_0000 != 0 { 0xFC00_0000 } else { 0 },
                ));
            }
            7 if op & 0x100_0000 != 0 => self.al_sistema(op >> 16 & 0xFF),
            7 if op & 0x10 != 0 => {
                // Hablar con el coprocesador: a quién, con qué y sobre qué.
                let que = op & 0xF_0FEF;
                if op & 0x10_0000 != 0 {
                    let v = m.leer_aparte(que);
                    if rd != 15 {
                        self.r[rd] = v;
                    }
                } else {
                    m.poner_aparte(que, self.r[rd]);
                }
            }
            _ => self.no_existe(),
        }
    }

    /// Leer o escribir un dato moviendo, antes o después, el registro que dice dónde.
    fn un_dato<M: Memoria>(
        &mut self,
        m: &mut M,
        op: u32,
        rn: usize,
        rd: usize,
        d: u32,
        hace: impl FnOnce(&mut Self, &mut M, u32, bool),
    ) {
        let (antes, suma) = (op & 0x100_0000 != 0, op & 0x80_0000 != 0);
        let (guarda, lee) = (op & 0x20_0000 != 0 || !antes, op & 0x10_0000 != 0);
        let base = self.r[rn];
        let movida = if suma {
            base.wrapping_add(d)
        } else {
            base.wrapping_sub(d)
        };
        // El valor que se guarda es el de antes de mover el registro.
        let suyo = self.r[rd];
        hace(self, m, if antes { movida } else { base }, lee);
        self.vueltas += u32::from(lee);
        let leido = self.r[rd];
        if !lee {
            self.r[rd] = suyo;
        }
        if guarda && !(lee && rn == rd) {
            self.r[rn] = movida.wrapping_add(if rn == 15 { 4 } else { 0 });
            if rn == 15 {
                self.ir_igual(self.r[15]);
            }
        }
        if lee && rd == 15 {
            if self.nuevo {
                self.ir(leido);
            } else {
                self.ir_igual(leido);
            }
        }
    }

    /// Multiplicar, cambiar un dato por otro y leer o escribir de dos en dos bytes.
    fn largas_sueltas(&mut self, m: &mut impl Memoria, op: u32) {
        let (rn, rd) = ((op >> 16 & 15) as usize, (op >> 12 & 15) as usize);
        let rm = (op & 15) as usize;
        match op >> 5 & 3 {
            0 if op & 0x100_0000 == 0 => {
                let (a, b) = (self.r[rm], self.r[(op >> 8 & 15) as usize]);
                let marca = op & 0x10_0000 != 0;
                self.vueltas += tarda_en_multiplicar(b, op & 0x80_0000 == 0 || op & 0x40_0000 != 0);
                if op & 0x80_0000 == 0 {
                    let mas = if op & 0x20_0000 != 0 { self.r[rd] } else { 0 };
                    let r = a.wrapping_mul(b).wrapping_add(mas);
                    self.r[rn] = r;
                    if marca {
                        self.signo_y_cero(r);
                    }
                    return;
                }
                let p = if op & 0x40_0000 != 0 {
                    (i64::from(a as i32) * i64::from(b as i32)) as u64
                } else {
                    u64::from(a) * u64::from(b)
                };
                let mas = if op & 0x20_0000 != 0 {
                    u64::from(self.r[rn]) << 32 | u64::from(self.r[rd])
                } else {
                    0
                };
                let p = p.wrapping_add(mas);
                (self.r[rd], self.r[rn]) = (p as u32, (p >> 32) as u32);
                if marca {
                    (self.n, self.z) = (p >> 63 != 0, p == 0);
                }
            }
            0 => {
                let (a, v) = (self.r[rn], self.r[rm]);
                self.vueltas += 1;
                self.r[rd] = if op & 0x40_0000 != 0 {
                    let antes = m.leer8(a);
                    m.poner8(a, v as u8);
                    antes.into()
                } else {
                    let antes = girada(m, a);
                    m.poner32(a & !3, v);
                    antes
                };
            }
            como => {
                let d = if op & 0x40_0000 != 0 {
                    op >> 4 & 0xF0 | op & 15
                } else {
                    self.r[rm]
                };
                let doble = self.nuevo && op & 0x10_0000 == 0 && como != 1;
                if doble && rd & 1 != 0 {
                    return self.no_existe();
                }
                // Los de ocho bytes se piden como si se escribieran.
                let op = if doble && como == 2 {
                    op | 0x10_0000
                } else {
                    op
                };
                let viejo = !self.nuevo;
                self.un_dato(m, op, rn, rd, d, |s, m, a, lee| match (como, lee) {
                    _ if doble => {
                        if lee {
                            s.r[rd] = m.leer32(a & !7);
                            s.r[rd + 1] = m.leer32(a & !7 | 4);
                        } else {
                            m.poner32(a & !7, s.r[rd]);
                            m.poner32(a & !7 | 4, s.r[rd + 1]);
                        }
                    }
                    (1, true) => {
                        let v = u32::from(m.leer16(a & !1));
                        s.r[rd] = if a & 1 != 0 && viejo {
                            v.rotate_right(8)
                        } else {
                            v
                        };
                    }
                    (2, true) => s.r[rd] = m.leer8(a) as i8 as u32,
                    (_, true) if a & 1 != 0 && viejo => s.r[rd] = m.leer8(a) as i8 as u32,
                    (_, true) => s.r[rd] = m.leer16(a & !1) as i16 as u32,
                    (_, false) => {
                        let v = s.r[rd].wrapping_add(if rd == 15 { 4 } else { 0 });
                        m.poner16(a & !1, v as u16);
                    }
                });
            }
        }
    }

    /// Leer y cambiar el estado, saltar y las cuentas de más del nuevo.
    fn de_estado(&mut self, op: u32) {
        let (rn, rd) = ((op >> 16 & 15) as usize, (op >> 12 & 15) as usize);
        let v = self.r[(op & 15) as usize];
        let guardado = op & 0x40_0000 != 0;
        if op & 0x200_0000 != 0 || op & 0xF0 == 0 {
            if op & 0x20_0000 == 0 {
                self.r[rd] = if guardado {
                    self.guardado()
                } else {
                    self.estado()
                };
                return;
            }
            let v = if op & 0x200_0000 != 0 {
                (op & 0xFF).rotate_right(op >> 7 & 30)
            } else {
                v
            };
            let mascara = (0..4)
                .filter(|i| op >> (16 + i) & 1 != 0)
                .fold(0, |s, i| s | 0xFF << (8 * i));
            if guardado {
                self.poner_guardado(self.guardado() & !mascara | v & mascara);
            } else {
                // Un programa normal solo cambia las marcas.
                let mascara = if self.modo & 0x1F == USUARIO {
                    mascara & 0xFF00_0000
                } else {
                    mascara
                };
                self.poner_estado(
                    (self.estado() & !mascara | v & mascara) & !CORTAS | self.modo & CORTAS,
                );
            }
            return;
        }
        match (op >> 4 & 15, op >> 21 & 3) {
            (1, 1) => self.ir(v),
            (1, 3) if self.nuevo => {
                self.r[rd] = v.leading_zeros();
            }
            (3, 1) if self.nuevo => {
                self.r[14] = self.pc;
                self.ir(v);
            }
            (5, que) if self.nuevo => {
                let (a, b) = (v as i32, self.r[rn] as i32);
                let b = if que & 2 != 0 {
                    self.tope(i64::from(b) * 2)
                } else {
                    b
                };
                let (a, b) = (i64::from(a), i64::from(b));
                self.r[rd] = self.tope(if que & 1 != 0 { a - b } else { a + b }) as u32;
            }
            (8.., que) if self.nuevo => {
                let medio = |v: u32, alto: bool| i64::from((v >> (16 * u32::from(alto))) as i16);
                let b = self.r[(op >> 8 & 15) as usize];
                let y = medio(b, op & 0x40 != 0);
                let p = if que == 1 {
                    (i64::from(v as i32) * y) >> 16
                } else {
                    medio(v, op & 0x20 != 0) * y
                };
                let mas = self.r[rd];
                if que == 2 {
                    let e = u64::from(self.r[rn]) << 32 | u64::from(mas);
                    let e = e.wrapping_add(p as u64);
                    (self.r[rd], self.r[rn]) = (e as u32, (e >> 32) as u32);
                    return;
                }
                let suma = que == 0 || que == 1 && op & 0x20 == 0;
                self.r[rn] = if suma {
                    let r = (p as u32).wrapping_add(mas);
                    self.saturada |= i32::try_from(p + i64::from(mas as i32)).is_err();
                    r
                } else {
                    p as u32
                };
            }
            _ => self.no_existe(),
        }
    }

    /// Sin pasarse de 32 bits. Si se pasa, se apunta.
    fn tope(&mut self, v: i64) -> i32 {
        i32::try_from(v).unwrap_or_else(|_| {
            self.saturada = true;
            if v < 0 { i32::MIN } else { i32::MAX }
        })
    }

    fn varios_datos(&mut self, m: &mut impl Memoria, op: u32) {
        let rn = (op >> 16 & 15) as usize;
        let (sube, lee, guarda) = (
            op & 0x80_0000 != 0,
            op & 0x10_0000 != 0,
            op & 0x20_0000 != 0,
        );
        let antes = op & 0x100_0000 != 0;
        let cuales = op & 0xFFFF;
        // Con la marca, los registros son los de un programa normal, si no se lee por dónde sigue.
        let de_usuario = op & 0x40_0000 != 0 && !(lee && cuales & 0x8000 != 0);
        let vuelve = op & 0x40_0000 != 0 && lee && cuales & 0x8000 != 0;
        let modo = self.modo;
        let base = self.r[rn];
        if de_usuario {
            let e = self.estado();
            self.poner_estado(e & !0x1F | SISTEMA);
        }
        // Ninguno es, por un descuido del chip, el último, y como si fueran todos.
        let (cuales, n) = match cuales.count_ones() {
            0 if self.nuevo => (0, 64),
            0 => (0x8000, 64),
            n => (cuales, n * 4),
        };
        let fin = if sube {
            base.wrapping_add(n)
        } else {
            base.wrapping_sub(n)
        };
        let mut a = if sube { base } else { fin };
        if antes == sube {
            a = a.wrapping_add(4);
        }
        let primero = cuales.trailing_zeros() as usize;
        let mut sigue = None;
        let mut leido_base = None;
        for i in (0..16).filter(|i| cuales >> i & 1 != 0) {
            if lee {
                let v = m.leer32(a & !3);
                match i {
                    15 => sigue = Some(v),
                    _ if i == rn => leido_base = Some(v),
                    _ => {}
                }
                if i != 15 {
                    self.r[i] = v;
                }
            } else {
                let v = match i {
                    15 => self.r[15].wrapping_add(4),
                    // Si no es el primero, ya se guarda movido.
                    _ if i == rn && guarda && i != primero && !self.nuevo => fin,
                    _ if i == rn && !de_usuario => base,
                    _ => self.r[i],
                };
                m.poner32(a & !3, v);
            }
            a = a.wrapping_add(4);
        }
        self.vueltas += u32::from(lee);
        if de_usuario {
            let e = self.estado();
            self.poner_estado(e & !0xFF | modo);
        }
        if guarda {
            let ultimo = cuales >> rn == 1;
            if !lee || leido_base.is_none() || self.nuevo && (!ultimo || cuales.count_ones() == 1) {
                self.r[rn] = fin;
            }
        }
        if let Some(v) = sigue {
            if vuelve {
                self.poner_estado(self.guardado());
                self.ir_igual(v);
            } else if self.nuevo {
                self.ir(v);
            } else {
                self.ir_igual(v);
            }
        }
    }

    /// Las que no miran las marcas.
    fn sin_condicion(&mut self, op: u32) {
        if op >> 25 & 7 == 5 {
            self.r[14] = self.pc;
            let lejos = ((op << 8) as i32 >> 6) as u32;
            self.ir(self.r[15].wrapping_add(lejos).wrapping_add(op >> 23 & 2) | 1);
        }
    }

    // Las cortas.

    fn corta(&mut self, m: &mut impl Memoria, op: u32) {
        let (d, s, o) = (
            (op & 7) as usize,
            (op >> 3 & 7) as usize,
            (op >> 6 & 7) as usize,
        );
        let grande = (op >> 8 & 7) as usize;
        let byte = op & 0xFF;
        match op >> 12 {
            0 | 1 if op >> 11 != 3 => {
                let (v, sale) = self.mover(op >> 11, self.r[s], op >> 6 & 31, true);
                self.signo_y_cero(v);
                (self.r[d], self.c) = (v, sale);
            }
            1 => {
                let b = if op & 0x400 != 0 { o as u32 } else { self.r[o] };
                self.r[d] = if op & 0x200 != 0 {
                    self.restar(self.r[s], b, true, true)
                } else {
                    self.sumar(self.r[s], b, false, true)
                };
            }
            2 | 3 => {
                let a = self.r[grande];
                match op >> 11 & 3 {
                    0 => {
                        self.signo_y_cero(byte);
                        self.r[grande] = byte;
                    }
                    1 => {
                        self.restar(a, byte, true, true);
                    }
                    2 => self.r[grande] = self.sumar(a, byte, false, true),
                    _ => self.r[grande] = self.restar(a, byte, true, true),
                }
            }
            4 => match op >> 10 & 3 {
                0 => self.cuentas_cortas(d, s, op >> 6 & 15),
                1 => self.con_los_altos(op),
                _ => {
                    self.r[grande] = m.leer32((self.r[15] & !3).wrapping_add(byte * 4));
                    self.vueltas += 1;
                }
            },
            5 => {
                let a = self.r[s].wrapping_add(self.r[o]);
                self.dato_corto(m, op >> 9 & 7, a, d);
            }
            6 => {
                let a = self.r[s].wrapping_add(op >> 4 & 0x7C);
                self.dato_corto(m, if op & 0x800 != 0 { 4 } else { 0 }, a, d);
            }
            7 => {
                let a = self.r[s].wrapping_add(op >> 6 & 31);
                self.dato_corto(m, if op & 0x800 != 0 { 6 } else { 2 }, a, d);
            }
            8 => {
                let a = self.r[s].wrapping_add(op >> 5 & 0x3E);
                self.dato_corto(m, if op & 0x800 != 0 { 5 } else { 1 }, a, d);
            }
            9 => {
                let a = self.r[13].wrapping_add(byte * 4);
                self.dato_corto(m, if op & 0x800 != 0 { 4 } else { 0 }, a, grande);
            }
            10 => {
                let a = if op & 0x800 != 0 {
                    self.r[13]
                } else {
                    self.r[15] & !3
                };
                self.r[grande] = a.wrapping_add(byte * 4);
            }
            11 => self.la_pila(m, op),
            12 => {
                // Como las largas de varios, subiendo y guardando.
                let lee = op >> 11 & 1;
                self.varios_datos(m, 0x08A0_0000 | lee << 20 | (grande as u32) << 16 | byte);
            }
            13 => match op >> 8 & 15 {
                15 => self.al_sistema(byte),
                14 => self.no_existe(),
                c => {
                    if self.cumple(c) {
                        self.ir_igual(self.r[15].wrapping_add(byte as u8 as i8 as u32 * 2));
                    }
                }
            },
            14 if op & 0x800 == 0 => {
                self.ir_igual(self.r[15].wrapping_add(((op << 21) as i32 >> 20) as u32));
            }
            14 | 15 => {
                let lejos = op & 0x7FF;
                if op >> 11 == 0x1E {
                    let alto = ((lejos << 21) as i32 >> 9) as u32;
                    self.r[14] = self.r[15].wrapping_add(alto);
                    return;
                }
                let a = self.r[14].wrapping_add(lejos * 2);
                self.r[14] = self.pc | 1;
                if op >> 11 == 0x1D {
                    if self.nuevo {
                        self.ir(a & !3);
                    } else {
                        self.no_existe();
                    }
                } else {
                    self.ir_igual(a);
                }
            }
            _ => self.no_existe(),
        }
    }

    fn cuentas_cortas(&mut self, d: usize, s: usize, que: u32) {
        let (a, b) = (self.r[d], self.r[s]);
        // Las que mueven bits y la que multiplica no están entre las largas de siempre.
        let como = match que {
            2 => 0,
            3 => 1,
            4 => 2,
            7 => 3,
            9 => {
                self.r[d] = self.restar(0, b, true, true);
                return;
            }
            13 => {
                self.vueltas += tarda_en_multiplicar(a, true);
                self.r[d] = a.wrapping_mul(b);
                return self.signo_y_cero(self.r[d]);
            }
            _ => {
                if let Some(v) = self.cuentas(que, a, b, self.c, true) {
                    self.r[d] = v;
                }
                return;
            }
        };
        let (v, sale) = self.mover(como, a, b & 0xFF, false);
        self.vueltas += 1;
        self.signo_y_cero(v);
        (self.r[d], self.c) = (v, sale);
    }

    /// Las que llegan a los ocho registros de arriba.
    fn con_los_altos(&mut self, op: u32) {
        let d = (op & 7 | op >> 4 & 8) as usize;
        let b = self.r[(op >> 3 & 15) as usize];
        match op >> 8 & 3 {
            1 => {
                self.restar(self.r[d], b, true, true);
            }
            3 => {
                if op & 0x80 != 0 && self.nuevo {
                    self.r[14] = self.pc | 1;
                }
                self.ir(b);
            }
            que => {
                let v = if que == 0 {
                    self.r[d].wrapping_add(b)
                } else {
                    b
                };
                if d == 15 {
                    self.ir_igual(v);
                } else {
                    self.r[d] = v;
                }
            }
        }
    }

    /// 0: palabra; 1: media; 2: byte; 3: byte con signo; 4 a 6, lo mismo leyendo; 7: media con signo.
    fn dato_corto(&mut self, m: &mut impl Memoria, que: u32, a: u32, d: usize) {
        let v = self.r[d];
        self.vueltas += u32::from(que > 2);
        self.r[d] = match que {
            0 => return m.poner32(a & !3, v),
            1 => return m.poner16(a & !1, v as u16),
            2 => return m.poner8(a, v as u8),
            4 => girada(m, a),
            5 => {
                let v = u32::from(m.leer16(a & !1));
                if a & 1 != 0 && !self.nuevo {
                    v.rotate_right(8)
                } else {
                    v
                }
            }
            6 => m.leer8(a).into(),
            7 if a & 1 == 0 || self.nuevo => m.leer16(a & !1) as i16 as u32,
            _ => m.leer8(a) as i8 as u32,
        };
    }

    fn la_pila(&mut self, m: &mut impl Memoria, op: u32) {
        match op >> 8 & 15 {
            0 => {
                let n = (op & 0x7F) * 4;
                self.r[13] = if op & 0x80 != 0 {
                    self.r[13].wrapping_sub(n)
                } else {
                    self.r[13].wrapping_add(n)
                };
            }
            4 | 5 => {
                let cuales = op & 0xFF | (op & 0x100) << 6;
                self.varios_datos(m, 0x092D_0000 | cuales);
            }
            12 | 13 => {
                let cuales = op & 0xFF | (op & 0x100) << 7;
                self.varios_datos(m, 0x08BD_0000 | cuales);
            }
            _ => self.no_existe(),
        }
    }
}

/// Una palabra pedida fuera de su sitio llega girada.
fn girada(m: &mut impl Memoria, a: u32) -> u32 {
    m.leer32(a & !3).rotate_right(8 * (a & 3))
}

/// Cuantos más bytes tiene el número, más tarda.
fn tarda_en_multiplicar(v: u32, con_signo: bool) -> u32 {
    let v = if con_signo && v >> 31 != 0 { !v } else { v };
    1 + (32 - v.leading_zeros()).div_ceil(8).max(1)
}
