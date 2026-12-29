//! Música de Nintendo DS sin el programa del juego: las canciones, los instrumentos y las grabaciones tal como los
//! guarda casi todos sus juegos (SDAT), y cuál de ellas es. Aquí está escrito de nuevo quien las toca, desde la
//! documentación pública del formato.

use crate::bytes::{le16, le32, trozo, u8_en};
use crate::nds::{Clase, Memoria, RELOJ, RITMO, Voz, mezclar};
use crate::{Falla, Maquina, Res};

/// Cada cuánto se mueve todo, en segundos.
const CADA: f64 = 64.0 * 2728.0 / 33_513_982.0;
const PISTAS: usize = 16;
/// Órdenes seguidas sin una espera. Más es que da vueltas.
const MAX_ORDENES: usize = 4096;
/// El silencio, en décimas de decibelio y con siete bits de decimales.
const CALLADA: i32 = -723 << 7;
/// La muestra que toca una onda cuadrada, a la altura del do central.
const PERIODO_CUADRADA: u32 = 8006;
/// Por dónde se busca una voz libre: las grabaciones dejan para el final las que saben hacer ondas.
const LIBRES: [usize; 16] = [4, 5, 6, 7, 2, 0, 3, 1, 8, 9, 10, 11, 14, 12, 15, 13];

struct Datos(Vec<u8>);

impl Memoria for Datos {
    fn byte(&self, a: u32) -> u8 {
        self.0.get(a as usize).copied().unwrap_or(0)
    }
}

/// Una lista de las que dicen dónde está cada cosa.
fn entrada(b: &[u8], info: usize, lista: usize, cual: usize) -> Res<usize> {
    let l = info + le32(b, info + 8 + lista * 4)? as usize;
    if cual >= le32(b, l)? as usize {
        return Err(Falla::Danado);
    }
    match le32(b, l + 4 + cual * 4)? as usize {
        0 => Err(Falla::Danado),
        d => Ok(info + d),
    }
}

/// Un archivo de los de dentro: dónde empieza y cuánto ocupa.
fn archivo(b: &[u8], cual: u16) -> Res<(usize, usize)> {
    let fat = le32(b, 0x20)? as usize;
    let d = fat + 12 + usize::from(cual) * 16;
    let (desde, mide) = (le32(b, d)? as usize, le32(b, d + 4)? as usize);
    trozo(b, desde, mide)?;
    Ok((desde, mide))
}

/// Cómo suena una nota de un instrumento.
#[derive(Clone, Copy, Default)]
struct Definicion {
    /// 1, una grabación; 2, una onda cuadrada; 3, ruido.
    clase: u8,
    cual: u16,
    de_donde: u16,
    base: u8,
    /// Cuánto tarda en subir, bajar y soltarse, y dónde se sostiene.
    envolvente: [u8; 4],
    lado: u8,
}

#[derive(Clone, Default)]
struct Pista {
    puesta: bool,
    va: usize,
    espera: u32,
    /// Espera a que acabe una nota sin duración.
    espera_nota: bool,
    vueltas: Vec<(usize, u8)>,
    instrumento: usize,
    espera_notas: bool,
    lado: u8,
    volumen: u8,
    expresion: u8,
    trasporte: i8,
    tuerce: i8,
    tuerce_tope: u8,
    prioridad: u8,
    liga: bool,
    /// De qué nota resbala, si resbala, cuánto tarda y lo que se añade.
    resbala: bool,
    resbala_nota: u8,
    resbala_tarda: u8,
    barrido: i16,
    /// Qué tiembla, cuánto, a qué ritmo, con qué alcance y cuándo empieza.
    tiembla_que: u8,
    tiembla_hondo: u8,
    tiembla_ritmo: u8,
    tiembla_alcance: u8,
    tiembla_espera: u16,
    envolvente: [Option<u8>; 4],
    cumple: bool,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Fase {
    #[default]
    Sube,
    Baja,
    Sostiene,
    Suelta,
}

/// Lo que mueve una voz mientras suena.
#[derive(Clone, Copy, Default)]
struct Nota {
    pista: usize,
    prioridad: u8,
    nota: u8,
    base: u8,
    velocidad: u8,
    lado: u8,
    /// En golpes de la canción; ninguno, hasta que se suelte.
    dura: Option<u32>,
    fase: Fase,
    nivel: i32,
    subir: i32,
    bajar: i32,
    sostiene: i32,
    soltar: i32,
    periodo: u32,
    barrido: i32,
    barrido_dura: u32,
    barrido_va: u32,
    /// Avanza con los golpes de la canción, y no cada vez que se mueve todo.
    barrido_a_golpes: bool,
    tiembla_va: u32,
    tiembla_espera: u32,
}

struct Composer {
    b: Datos,
    /// Dónde empieza la canción, y sus cuatro archivos de grabaciones.
    cancion: usize,
    banco: usize,
    grabaciones: [Option<usize>; 4],
    volumen: u8,
    pistas: Vec<Pista>,
    voces: [Voz; 16],
    notas: [Nota; 16],
    tempo: u16,
    golpe: u32,
    maestro: u8,
    variables: [i16; 32],
    azar: u32,
    falta: f64,
    acabada: bool,
}

pub fn maquina(sdat: Vec<u8>, cual: u32) -> Res<Box<dyn Maquina>> {
    let b = sdat;
    if !b.starts_with(b"SDAT") {
        return Err(Falla::Danado);
    }
    let info = le32(&b, 0x18)? as usize;
    let s = entrada(&b, info, 0, cual as usize)?;
    let (cancion, _) = archivo(&b, le16(&b, s)?)?;
    let banco = entrada(&b, info, 2, le16(&b, s + 4)?.into())?;
    let mut grabaciones = [None; 4];
    for (n, g) in grabaciones.iter_mut().enumerate() {
        let cual = le16(&b, banco + 4 + n * 2)?;
        if cual != 0xFFFF {
            let d = entrada(&b, info, 3, cual.into())?;
            *g = Some(archivo(&b, le16(&b, d)?)?.0);
        }
    }
    let mut pistas = vec![Pista::default(); PISTAS];
    pistas[0] = Pista::nueva(0);
    Ok(Box::new(Composer {
        banco: archivo(&b, le16(&b, banco)?)?.0,
        cancion: cancion + le32(&b, cancion + 0x18)? as usize,
        grabaciones,
        volumen: u8_en(&b, s + 6)?,
        pistas,
        voces: [Voz::default(); 16],
        notas: [Nota::default(); 16],
        tempo: 120,
        golpe: 240,
        maestro: 127,
        variables: [-1; 32],
        azar: 0x1234_5678,
        falta: 0.0,
        acabada: false,
        b: Datos(b),
    }))
}

impl Pista {
    fn nueva(va: usize) -> Self {
        Self {
            puesta: true,
            va,
            espera_notas: true,
            lado: 64,
            volumen: 127,
            expresion: 127,
            tuerce_tope: 2,
            prioridad: 64,
            resbala_nota: 60,
            tiembla_ritmo: 16,
            tiembla_alcance: 1,
            cumple: true,
            ..Self::default()
        }
    }
}

/// Un volumen de 0 a 127, en décimas de decibelio.
fn decibelios(v: u8) -> i32 {
    match v {
        0 => -723,
        127.. => 0,
        _ => ((400.0 * (f64::from(v) / 127.0).log10()).round() as i32).max(-722),
    }
}

/// Lo que baja cada vez, según lo que tarde.
fn cuesta(v: u8) -> i32 {
    match v {
        127.. => 0xFFFF,
        126 => 0x3C00,
        0..50 => i32::from(v) * 2 + 1,
        _ => 0x1E00 / (126 - i32::from(v)),
    }
}

/// Lo que le queda al silencio cada vez, al subir.
fn subida(v: u8) -> i32 {
    const PRONTO: [i32; 19] = [
        0, 1, 5, 14, 26, 38, 51, 63, 73, 84, 92, 100, 109, 116, 123, 127, 132, 137, 143,
    ];
    match v {
        109.. => PRONTO[usize::from(127 - v.min(127))],
        _ => 255 - i32::from(v),
    }
}

impl Composer {
    fn azar(&mut self) -> u32 {
        self.azar = self
            .azar
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        self.azar >> 16
    }

    fn sigue(&mut self, p: usize) -> u8 {
        let a = self.cancion + self.pistas[p].va;
        self.pistas[p].va += 1;
        // Pasado el final, el final.
        self.b.0.get(a).copied().unwrap_or(0xFF)
    }

    fn sigue_varios(&mut self, p: usize, n: usize) -> u32 {
        (0..n).fold(0, |v, i| v | u32::from(self.sigue(p)) << (8 * i))
    }

    fn largo(&mut self, p: usize) -> u32 {
        let mut v = 0;
        for _ in 0..4 {
            let b = self.sigue(p);
            v = v << 7 | u32::from(b & 0x7F);
            if b & 0x80 == 0 {
                break;
            }
        }
        v
    }

    /// Lo que lleva detrás una orden: tal cual, al azar entre dos números o lo que valga una variable.
    fn dato(&mut self, p: usize, como: u8, n: usize) -> i32 {
        match como {
            0xA0 => {
                let (a, b) = (
                    self.sigue_varios(p, 2) as i16,
                    self.sigue_varios(p, 2) as i16,
                );
                let ancho = (i32::from(b) - i32::from(a) + 1).max(1);
                i32::from(a) + ((self.azar() as i32 * ancho) >> 16)
            }
            0xA1 => {
                let v = self.sigue(p);
                self.variables[usize::from(v & 31)].into()
            }
            _ if n == 0 => self.largo(p) as i32,
            _ => self.sigue_varios(p, n) as i32,
        }
    }

    /// Un golpe de una pista.
    fn golpear(&mut self, p: usize) {
        if !self.pistas[p].puesta {
            return;
        }
        if self.pistas[p].espera_nota {
            let suena = (0..16).any(|n| self.voces[n].suena && self.notas[n].pista == p);
            self.pistas[p].espera_nota = suena;
            if suena {
                return;
            }
        }
        if self.pistas[p].espera > 0 {
            self.pistas[p].espera -= 1;
            if self.pistas[p].espera > 0 {
                return;
            }
        }
        for _ in 0..MAX_ORDENES {
            let t = &self.pistas[p];
            if !t.puesta || t.espera > 0 || t.espera_nota {
                return;
            }
            self.orden(p);
        }
        self.acabada = true;
    }

    fn orden(&mut self, p: usize) {
        let mut que = self.sigue(p);
        let mut hace = true;
        if que == 0xA2 {
            hace = self.pistas[p].cumple;
            que = self.sigue(p);
        }
        let mut como = 0;
        if matches!(que, 0xA0 | 0xA1) {
            como = que;
            que = self.sigue(p);
        }
        if que < 0x80 {
            let velocidad = self.sigue(p);
            let dura = self.dato(p, como, 0).max(0) as u32;
            if hace {
                self.tocar(p, que, velocidad, dura);
            }
            return;
        }
        match que {
            0x80 | 0x81 => {
                let v = self.dato(p, como, 0);
                if hace && que == 0x80 {
                    self.pistas[p].espera = v.max(0) as u32;
                } else if hace {
                    self.pistas[p].instrumento = v.max(0) as usize;
                }
            }
            0x93 => {
                let n = usize::from(self.sigue(p) & 15);
                let a = self.sigue_varios(p, 3) as usize;
                if hace && n != p {
                    self.pistas[n] = Pista::nueva(a);
                }
            }
            0x94 | 0x95 => {
                let a = self.sigue_varios(p, 3) as usize;
                let t = &mut self.pistas[p];
                if hace {
                    if que == 0x95 && t.vueltas.len() < 3 {
                        t.vueltas.push((t.va, 0));
                    }
                    t.va = a;
                }
            }
            0xB0..=0xBD => {
                let n = usize::from(self.sigue(p) & 31);
                let v = self.dato(p, como, 2) as i16;
                if hace {
                    self.cuenta(p, que, n, v);
                }
            }
            0xE0 | 0xE1 | 0xE3 => {
                let v = self.dato(p, como, 2);
                let t = &mut self.pistas[p];
                match que {
                    _ if !hace => {}
                    0xE0 => t.tiembla_espera = v as u16,
                    0xE1 => self.tempo = (v as u16).min(1023),
                    _ => t.barrido = v as i16,
                }
            }
            0xC0..=0xDF => {
                let v = self.dato(p, como, 1);
                if hace {
                    self.ajustar(p, que, v);
                }
            }
            0xFC => {
                let t = &mut self.pistas[p];
                if let Some((a, quedan)) = t.vueltas.last_mut()
                    && hace
                {
                    // Cero vueltas es que no acaba.
                    let acaba = *quedan == 1;
                    *quedan = quedan.saturating_sub(1);
                    if acaba {
                        t.vueltas.pop();
                    } else {
                        t.va = *a;
                    }
                }
            }
            0xFD => {
                let t = &mut self.pistas[p];
                if hace && let Some((a, _)) = t.vueltas.pop() {
                    t.va = a;
                }
            }
            0xFE => {
                self.sigue_varios(p, 2);
            }
            0xFF if hace => {
                self.pistas[p].puesta = false;
                self.acabada |= !self.pistas.iter().any(|t| t.puesta);
            }
            _ => {}
        }
    }

    fn cuenta(&mut self, p: usize, que: u8, n: usize, v: i16) {
        let a = self.variables[n];
        let azar = self.azar() as i32;
        self.variables[n] = match que {
            0xB0 => v,
            0xB1 => a.wrapping_add(v),
            0xB2 => a.wrapping_sub(v),
            0xB3 => a.wrapping_mul(v),
            0xB4 => a.checked_div(v).unwrap_or(a),
            0xB5 if v >= 0 => a.checked_shl(v as u32).unwrap_or(0),
            0xB5 => a >> v.unsigned_abs().min(15),
            0xB6 => {
                let r = (azar * (i32::from(v.unsigned_abs()) + 1)) >> 16;
                if v < 0 { -r as i16 } else { r as i16 }
            }
            _ => {
                self.pistas[p].cumple = match que {
                    0xB8 => a == v,
                    0xB9 => a >= v,
                    0xBA => a > v,
                    0xBB => a <= v,
                    0xBC => a < v,
                    0xBD => a != v,
                    _ => return,
                };
                a
            }
        };
    }

    fn ajustar(&mut self, p: usize, que: u8, v: i32) {
        let b = v as u8;
        let t = &mut self.pistas[p];
        match que {
            0xC0 => t.lado = b.min(127),
            0xC1 => t.volumen = b,
            0xC2 => self.maestro = b,
            0xC3 => t.trasporte = b as i8,
            0xC4 => t.tuerce = b as i8,
            0xC5 => t.tuerce_tope = b,
            0xC6 => t.prioridad = b,
            0xC7 => t.espera_notas = b != 0,
            0xC8 => {
                t.liga = b != 0;
                self.soltar_las_de(p);
            }
            0xC9 => (t.resbala_nota, t.resbala) = ((v + i32::from(t.trasporte)) as u8, true),
            0xCA => t.tiembla_hondo = b,
            0xCB => t.tiembla_ritmo = b,
            0xCC => t.tiembla_que = b,
            0xCD => t.tiembla_alcance = b,
            0xCE => t.resbala = b != 0,
            0xCF => t.resbala_tarda = b,
            0xD0..=0xD3 => t.envolvente[usize::from(que - 0xD0)] = Some(b),
            0xD4 if t.vueltas.len() < 3 => t.vueltas.push((t.va, b)),
            0xD5 => t.expresion = b,
            _ => {}
        }
    }

    fn soltar_las_de(&mut self, p: usize) {
        for n in &mut self.notas {
            if n.pista == p {
                (n.fase, n.dura) = (Fase::Suelta, None);
            }
        }
    }

    /// Cómo suena la nota `nota` del instrumento `cual`.
    fn definicion(&self, cual: usize, nota: u8) -> Res<Definicion> {
        let (b, banco) = (&self.b.0, self.banco);
        if cual >= le32(b, banco + 0x38)? as usize {
            return Err(Falla::Danado);
        }
        let r = le32(b, banco + 0x3C + cual * 4)?;
        let (tipo, d) = (r as u8, banco + (r >> 8 & 0xFFFF) as usize);
        let (clase, d) = match tipo {
            1..=15 => (tipo, d),
            16 => {
                let (bajo, alto) = (u8_en(b, d)?, u8_en(b, d + 1)?);
                if nota < bajo || nota > alto {
                    return Err(Falla::Vacio);
                }
                let d = d + 2 + usize::from(nota - bajo) * 12;
                (u8_en(b, d)?, d + 2)
            }
            17 => {
                let zonas = trozo(b, d, 8)?;
                let n = zonas.iter().position(|z| nota <= *z).ok_or(Falla::Vacio)?;
                let d = d + 8 + n * 12;
                (u8_en(b, d)?, d + 2)
            }
            _ => return Err(Falla::Vacio),
        };
        let t = trozo(b, d, 10)?;
        Ok(Definicion {
            clase,
            cual: le16(t, 0)?,
            de_donde: le16(t, 2)?,
            base: t[4],
            envolvente: [t[5], t[6], t[7], t[8]],
            lado: t[9],
        })
    }

    /// Prepara la voz con su grabación. Dice las vueltas por muestra a su altura.
    fn preparar(&self, d: &Definicion, v: &mut Voz) -> Res<u32> {
        *v = Voz::default();
        if d.clase != 1 {
            (v.clase, v.ciclo) = (Clase::Hecha, (d.cual & 7) as u8);
            return Ok(PERIODO_CUADRADA);
        }
        let b = &self.b.0;
        let g = self.grabaciones[usize::from(d.de_donde & 3)].ok_or(Falla::Danado)?;
        if u32::from(d.cual) >= le32(b, g + 0x38)? {
            return Err(Falla::Danado);
        }
        let s = g + le32(b, g + 0x3C + usize::from(d.cual) * 4)? as usize;
        v.clase = match u8_en(b, s)? {
            0 => Clase::De8,
            1 => Clase::De16,
            _ => Clase::Adpcm,
        };
        v.repite = u8_en(b, s + 1)? != 0;
        v.vuelve = u32::from(le16(b, s + 6)?) * 4;
        v.mide = le32(b, s + 8)?.saturating_mul(4).saturating_add(v.vuelve);
        v.desde = (s + 12) as u32;
        let periodo = le16(b, s + 4)?;
        Ok(if periodo != 0 {
            periodo.into()
        } else {
            (RELOJ / f64::from(le16(b, s + 2)?.max(1))) as u32
        })
    }

    fn tocar(&mut self, p: usize, nota: u8, velocidad: u8, dura: u32) {
        let t = self.pistas[p].clone();
        let nota = (i32::from(nota) + i32::from(t.trasporte)).clamp(0, 127) as u8;
        if t.espera_notas {
            self.pistas[p].espera = dura;
            self.pistas[p].espera_nota = dura == 0;
        }
        let ligada = t.liga.then(|| {
            (0..16).find(|n| {
                self.voces[*n].suena
                    && self.notas[*n].pista == p
                    && self.notas[*n].fase != Fase::Suelta
            })
        });
        let n = if let Some(Some(n)) = ligada {
            (self.notas[n].nota, self.notas[n].velocidad) = (nota, velocidad);
            n
        } else {
            let Ok(d) = self.definicion(t.instrumento, nota) else {
                return;
            };
            let Some(n) = self.voz_libre(d.clase, t.prioridad) else {
                return;
            };
            let mut v = Voz::default();
            let Ok(periodo) = self.preparar(&d, &mut v) else {
                self.voces[n].suena = false;
                return;
            };
            v.empezar(&self.b);
            self.voces[n] = v;
            let e: [u8; 4] = std::array::from_fn(|i| t.envolvente[i].unwrap_or(d.envolvente[i]));
            self.notas[n] = Nota {
                pista: p,
                prioridad: t.prioridad,
                nota,
                base: if d.clase == 1 { d.base } else { 60 },
                velocidad,
                lado: d.lado,
                nivel: CALLADA,
                subir: subida(e[0]),
                bajar: cuesta(e[1]),
                sostiene: decibelios(e[2]) << 7,
                soltar: cuesta(e[3]),
                periodo,
                tiembla_espera: t.tiembla_espera.into(),
                ..Nota::default()
            };
            n
        };
        let x = &mut self.notas[n];
        // Ligada, dura hasta que se suelte la liga.
        x.dura = (dura > 0 && !t.liga).then_some(dura);
        x.barrido = t.barrido.into();
        if t.resbala {
            x.barrido += (i32::from(t.resbala_nota) - i32::from(nota)) * 64;
        }
        (x.barrido_va, x.barrido_a_golpes) = (0, t.resbala_tarda == 0);
        x.barrido_dura = if t.resbala_tarda == 0 {
            dura
        } else {
            let t = u32::from(t.resbala_tarda);
            (t * t * x.barrido.unsigned_abs()) >> 11
        };
        self.pistas[p].resbala_nota = nota;
    }

    /// Una voz que esté callada o, si no la hay, la que menos importe.
    fn voz_libre(&self, clase: u8, prioridad: u8) -> Option<usize> {
        let sirve = |n: &usize| match clase {
            2 => (8..14).contains(n),
            3 => *n >= 14,
            _ => true,
        };
        let cuesta = |n: &usize| {
            let x = &self.notas[*n];
            let suena = self.voces[*n].suena;
            let importa = if x.fase == Fase::Suelta {
                1
            } else {
                x.prioridad
            };
            (
                suena,
                if suena { importa } else { 0 },
                if suena { x.nivel } else { 0 },
            )
        };
        let n = LIBRES.into_iter().filter(sirve).min_by_key(cuesta)?;
        (!cuesta(&n).0 || cuesta(&n).1 <= prioridad).then_some(n)
    }

    /// Mueve todas las voces.
    fn mover(&mut self) {
        for n in 0..16 {
            if !self.voces[n].suena {
                continue;
            }
            let x = &mut self.notas[n];
            let t = &self.pistas[x.pista];
            match x.fase {
                Fase::Sube => {
                    x.nivel = x.nivel * x.subir / 255;
                    if x.nivel == 0 {
                        x.fase = Fase::Baja;
                    }
                }
                Fase::Baja => {
                    x.nivel -= x.bajar;
                    if x.nivel <= x.sostiene {
                        (x.nivel, x.fase) = (x.sostiene, Fase::Sostiene);
                    }
                }
                Fase::Sostiene => {}
                Fase::Suelta => {
                    x.nivel -= x.soltar;
                    if x.nivel <= CALLADA {
                        self.voces[n].suena = false;
                        continue;
                    }
                }
            }
            let mut tiembla = [0.0; 3];
            if x.tiembla_espera > 0 {
                x.tiembla_espera -= 1;
            } else if t.tiembla_hondo > 0 {
                let onda = (f64::from(x.tiembla_va) / 32_768.0 * std::f64::consts::TAU).sin();
                let v = onda * f64::from(t.tiembla_hondo) * f64::from(t.tiembla_alcance) / 128.0;
                tiembla[usize::from(t.tiembla_que.min(2))] = v;
                x.tiembla_va = (x.tiembla_va + (u32::from(t.tiembla_ritmo) << 6)) & 0x7FFF;
            }
            let mut tono = f64::from((i32::from(x.nota) - i32::from(x.base)) * 64)
                + f64::from(t.tuerce) * f64::from(t.tuerce_tope) / 2.0
                + tiembla[0] * 64.0;
            if x.barrido_va < x.barrido_dura {
                let queda = f64::from(x.barrido_dura - x.barrido_va) / f64::from(x.barrido_dura);
                tono += f64::from(x.barrido) * queda;
                x.barrido_va += u32::from(!x.barrido_a_golpes);
            }
            let volumen = f64::from(x.nivel) / 128.0
                + f64::from(
                    [
                        x.velocidad,
                        t.volumen,
                        t.expresion,
                        self.maestro,
                        self.volumen,
                    ]
                    .map(decibelios)
                    .iter()
                    .sum::<i32>(),
                )
                + tiembla[1] * 60.0;
            let lado = i32::from(t.lado) + i32::from(x.lado) - 64 + (tiembla[2] * 64.0) as i32;
            let v = &mut self.voces[n];
            v.volumen = if volumen <= -723.0 {
                0.0
            } else {
                10_f64.powf(volumen.min(0.0) / 200.0) as f32
            };
            v.lado = lado.clamp(0, 127) as u8;
            v.periodo =
                (f64::from(x.periodo) * 2_f64.powf(-tono / 768.0)).clamp(16.0, 65_535.0) as u32;
        }
    }

    fn avanzar(&mut self) {
        while self.golpe >= 240 {
            self.golpe -= 240;
            for x in &mut self.notas {
                x.barrido_va += u32::from(x.barrido_a_golpes);
                if let Some(d) = &mut x.dura {
                    *d = d.saturating_sub(1);
                    if *d == 0 {
                        (x.fase, x.dura) = (Fase::Suelta, None);
                    }
                }
            }
            for p in 0..PISTAS {
                self.golpear(p);
            }
        }
        self.golpe += u32::from(self.tempo);
        self.mover();
    }
}

impl Maquina for Composer {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        for s in sale {
            if self.falta <= 0.0 {
                self.avanzar();
                self.falta += CADA * f64::from(RITMO);
            }
            self.falta -= 1.0;
            *s = mezclar(&mut self.voces, &self.b)
                .map(|v| (v * 16_000.0).clamp(-32_768.0, 32_767.0) as i16);
        }
    }

    fn acabada(&self) -> bool {
        self.acabada && self.voces.iter().all(|v| !v.suena)
    }
}
