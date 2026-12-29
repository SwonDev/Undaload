//! Música de módulos: partituras con sus propios instrumentos, de los ochenta y los noventa. Los cuatro formatos de
//! siempre (MOD, XM, S3M e IT) los toca `xmrsplayer`; los menos comunes se pasan antes a XM.

use xmrs::prelude::Module;
use xmrsplayer::prelude::XmrsPlayer;

use crate::bytes::{be16, be32, le16, le32, limpio, nombre, trozo, u8_en};
use crate::{Cartel, Falla, Maquina, Pista, Res, dbm, ptm};

const RITMO: u32 = 44_100;
/// La nota de los demás en la cuenta de los XM, que pone el do central en la 49.
const DO: u8 = 25;

/// ¿Es un módulo?
pub fn lo_es(cabeza: &[u8], extension: &str) -> bool {
    let en = |i: usize, que: &[u8]| cabeza.get(i..).is_some_and(|r| r.starts_with(que));
    en(0, b"Extended Module: ")
        || en(0, b"IMPM")
        || en(44, b"SCRM")
        || en(0, b"MTM")
        || en(0, b"OKTASONG")
        || dbm::lo_es(cabeza)
        || ptm::lo_es(cabeza)
        || extension == "669" && (en(0, b"if") || en(0, b"JN"))
        || extension == "stm" && (en(20, b"!Scream!") || en(20, b"BMOD2STM") || en(28, b"\x1a\x02"))
        || matches!(extension, "mod" | "nst" | "wow" | "m15" | "umx") && cabeza.len() > 1084
        || de_amiga(cabeza)
}

/// Los MOD llevan su marca detrás de los instrumentos, y dice cuántos canales tienen.
fn de_amiga(cabeza: &[u8]) -> bool {
    let Some(m) = cabeza.get(1080..1084) else {
        return false;
    };
    matches!(
        m,
        b"M.K." | b"M!K!" | b"FLT4" | b"FLT8" | b"4CHN" | b"6CHN" | b"8CHN" | b"CD81" | b"OKTA"
    ) || m[0].is_ascii_digit() && m[1].is_ascii_digit() && &m[2..] == b"CH"
}

fn leer(b: &[u8]) -> Res<Module> {
    let suyo = if b.starts_with(b"MTM") {
        de_mtm(b)?.en_xm()
    } else if b.starts_with(b"OKTASONG") {
        de_okt(b)?.en_xm()
    } else if dbm::lo_es(b) {
        dbm::leer(b)?.en_xm()
    } else if ptm::lo_es(b) {
        ptm::leer(b)?.en_xm()
    } else if matches!(b.get(20..28), Some(b"!Scream!" | b"BMOD2STM"))
        || b.get(28..30) == Some(b"\x1a\x02")
    {
        de_stm(b)?.en_xm()
    } else if (b.starts_with(b"if") || b.starts_with(b"JN")) && !de_amiga(b) {
        de_669(b)?.en_xm()
    } else if b.starts_with(b"\xc1\x83\x2a\x9e") {
        // Un paquete de Unreal: el módulo va entero en algún sitio de dentro.
        let i = (0..b.len().saturating_sub(48))
            .find(|i| {
                let r = &b[*i..];
                r.starts_with(b"IMPM")
                    || r.starts_with(b"Extended Module: ")
                    || &r[44..48] == b"SCRM"
            })
            .ok_or(Falla::NoEs)?;
        b[i..].to_vec()
    } else {
        return Module::load(b).map_err(|_| Falla::NoEs);
    };
    Module::load(&suyo).map_err(|_| Falla::Danado)
}

pub fn cartel(b: &[u8]) -> Res<Cartel> {
    let m = leer(b)?;
    Ok(Cartel {
        formato: "Música de módulos".to_owned(),
        pistas: vec![Pista {
            titulo: limpio(&m.name),
            ..Pista::default()
        }],
        ..Cartel::default()
    })
}

struct Modulo<'a> {
    musica: XmrsPlayer<'a>,
    acabada: bool,
}

/// Lo que lo toca. Un módulo dice él cuándo acaba.
pub fn con_maquina<T>(b: &[u8], con: impl FnOnce(&mut dyn Maquina) -> Res<T>) -> Res<T> {
    let modulo = leer(b)?;
    let mut musica = XmrsPlayer::new(&modulo, RITMO, 0);
    musica.set_max_loop_count(1);
    con(&mut Modulo {
        musica,
        acabada: false,
    })
}

impl Maquina for Modulo<'_> {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        for s in sale {
            if let (Some(a), Some(b)) = (self.musica.next(), self.musica.next()) {
                *s = [a, b];
            } else {
                self.acabada = true;
                *s = [0; 2];
            }
        }
    }

    fn acabada(&self) -> bool {
        self.acabada
    }
}

/// Una casilla, ya con los números de un XM.
#[derive(Clone, Copy, Default)]
pub struct Casilla {
    pub nota: u8,
    pub instrumento: u8,
    pub volumen: u8,
    pub efecto: u8,
    pub cuanto: u8,
}

/// Cómo cambia el volumen o el lado mientras suena una nota: cuándo y cuánto, de 0 a 64.
#[derive(Clone, Default)]
pub struct Envolvente {
    pub puntos: Vec<(u16, u16)>,
    /// Dónde espera a que se suelte la nota y entre qué dos puntos da vueltas.
    pub espera: Option<u8>,
    pub vuelta: Option<(u8, u8)>,
}

#[derive(Default)]
pub struct Muestra {
    pub nombre: String,
    /// Con signo.
    pub datos: Vec<i16>,
    pub bits16: bool,
    /// Desde dónde y cuánto se repite.
    pub vuelta: Option<(usize, usize)>,
    /// Al acabar vuelve hacia atrás.
    pub vaiven: bool,
    pub volumen: u8,
    /// De qué lado cae, si lo dice.
    pub lado: Option<u8>,
    /// A cuántas muestras por segundo suena su do central.
    pub ritmo: f64,
    pub afina: i8,
    /// La del volumen y la del lado.
    pub envolventes: [Envolvente; 2],
}

/// Un módulo de los raros, antes de ser un XM.
#[derive(Default)]
pub struct Raro {
    pub nombre: String,
    pub canales: usize,
    pub ordenes: Vec<u8>,
    /// Por filas, y dentro de cada una, por canales.
    pub patrones: Vec<Vec<Casilla>>,
    pub muestras: Vec<Muestra>,
    pub pasos: u16,
    pub pulso: u16,
    /// De qué lado cae cada canal.
    pub lados: Vec<u8>,
}

/// Las notas que un XM sabe escribir.
pub fn nota(n: u8) -> u8 {
    if (1..=96).contains(&n) { n } else { 0 }
}

pub fn volumen(v: u8) -> u8 {
    0x10 + v.min(64)
}

impl Muestra {
    /// Lo que un XM dice de un instrumento detrás de su tamaño: qué suena en cada nota, sus envolventes y ceros.
    fn envolventes_en(&self, b: &mut Vec<u8>) {
        let desde = b.len();
        b.extend([0; 96]);
        let mut resumen = [0_u8; 10];
        for (n, e) in self.envolventes.iter().enumerate() {
            // Caben doce puntos. Si hay más, se queda sin los del final.
            let puntos = e.puntos.len().min(12);
            for i in 0..12 {
                let (cuando, cuanto) = e.puntos.get(i).copied().unwrap_or_default();
                b.extend(cuando.to_le_bytes());
                b.extend(cuanto.min(64).to_le_bytes());
            }
            let cabe = |p: u8| usize::from(p) < puntos;
            let espera = e.espera.filter(|p| cabe(*p));
            let vuelta = e.vuelta.filter(|v| cabe(v.0) && cabe(v.1));
            resumen[n] = puntos as u8;
            resumen[2 + n * 3] = espera.unwrap_or(0);
            [resumen[3 + n * 3], resumen[4 + n * 3]] = vuelta.map_or([0; 2], |v| [v.0, v.1]);
            resumen[8 + n] = u8::from(puntos > 0)
                | u8::from(espera.is_some()) << 1
                | u8::from(vuelta.is_some()) << 2;
        }
        b.extend(resumen);
        b.resize(desde + 263 - 33, 0);
    }
}

impl Raro {
    fn en_xm(&self) -> Vec<u8> {
        let mut b = b"Extended Module: ".to_vec();
        let texto = |b: &mut Vec<u8>, t: &str, n: usize| {
            let suyo: Vec<u8> = t
                .chars()
                .map(|c| u8::try_from(c).unwrap_or(b'?'))
                .take(n)
                .collect();
            let falta = n - suyo.len();
            b.extend(suyo);
            b.extend(std::iter::repeat_n(0, falta));
        };
        let corto = |b: &mut Vec<u8>, v: usize| b.extend((v as u16).to_le_bytes());
        let largo = |b: &mut Vec<u8>, v: usize| b.extend((v as u32).to_le_bytes());
        texto(&mut b, &self.nombre, 20);
        b.push(0x1A);
        texto(&mut b, "Undaload", 20);
        corto(&mut b, 0x104);
        largo(&mut b, 276);
        corto(&mut b, self.ordenes.len().min(256));
        corto(&mut b, 0);
        corto(&mut b, self.canales);
        corto(&mut b, self.patrones.len().min(256));
        corto(&mut b, self.muestras.len());
        corto(&mut b, 0);
        corto(&mut b, usize::from(self.pasos.clamp(1, 31)));
        corto(&mut b, usize::from(self.pulso.clamp(32, 255)));
        let mut ordenes = [0; 256];
        for (o, v) in ordenes.iter_mut().zip(&self.ordenes) {
            *o = *v;
        }
        b.extend(ordenes);
        for p in self.patrones.iter().take(256) {
            largo(&mut b, 9);
            b.push(0);
            corto(&mut b, p.len() / self.canales);
            corto(&mut b, p.len() * 5);
            let mut p = p.clone();
            // Tras una vuelta, un XM empieza el patrón siguiente por donde empezaba ella: aquí se le dice que no.
            if p.iter()
                .any(|c| c.efecto == 0x0E && c.cuanto > 0x60 && c.cuanto < 0x70)
            {
                let ultima = p.len() - self.canales;
                poner_en_fila(&mut p[ultima..], 0x0D, 0);
            }
            for c in p {
                b.extend([c.nota, c.instrumento, c.volumen, c.efecto, c.cuanto]);
            }
        }
        for m in &self.muestras {
            largo(&mut b, 263);
            texto(&mut b, &m.nombre, 22);
            b.push(0);
            corto(&mut b, 1);
            largo(&mut b, 40);
            m.envolventes_en(&mut b);
            let ancho = 1 + usize::from(m.bits16);
            let (desde, cuanto) = m.vuelta.unwrap_or((0, 0));
            largo(&mut b, m.datos.len() * ancho);
            largo(&mut b, desde * ancho);
            largo(&mut b, cuanto * ancho);
            let tonos = if m.ritmo > 0.0 {
                12.0 * (m.ritmo / 8363.0).log2()
            } else {
                0.0
            };
            let enteros = tonos.round().clamp(-90.0, 90.0);
            let fino = ((tonos - enteros) * 128.0) as i8;
            b.push(m.volumen.min(64));
            b.push(fino.saturating_add(m.afina) as u8);
            let repite = u8::from(cuanto > 0) << u8::from(m.vaiven);
            b.push(repite | u8::from(m.bits16) << 4);
            b.push(m.lado.unwrap_or(0x80));
            b.push(enteros as i8 as u8);
            b.push(0);
            texto(&mut b, &m.nombre, 22);
            // Se guarda lo que cambia de una a la siguiente.
            let mut antes = 0_i16;
            for v in &m.datos {
                let d = v.wrapping_sub(antes);
                antes = *v;
                if m.bits16 {
                    b.extend(d.to_le_bytes());
                } else {
                    b.push(d as u8);
                }
            }
        }
        b
    }

    /// Reparte los canales como dice el archivo: un XM solo sabe hacerlo desde la partitura.
    pub fn repartir(&mut self) {
        let Some(primero) = self.ordenes.first().copied() else {
            return;
        };
        let Some(p) = self.patrones.get_mut(usize::from(primero)) else {
            return;
        };
        for (c, lado) in p.iter_mut().zip(&self.lados) {
            if c.efecto == 0 && c.cuanto == 0 {
                (c.efecto, c.cuanto) = (8, *lado);
            }
        }
    }
}

/// Un efecto de los que valen para todos los canales, donde haya sitio.
pub fn poner_en_fila(fila: &mut [Casilla], efecto: u8, cuanto: u8) {
    let libre = fila.iter_mut().find(|c| c.efecto == 0 && c.cuanto == 0);
    if let Some(c) = libre {
        (c.efecto, c.cuanto) = (efecto, cuanto);
    }
}

/// Las grabaciones de ocho bits, con su signo o sin él.
fn de_ocho(b: &[u8], sin_signo: bool) -> Vec<i16> {
    let quita = if sin_signo { 0x80 } else { 0 };
    b.iter().map(|v| i16::from((v ^ quita) as i8)).collect()
}

/// Lo que se repite, si cabe dentro.
fn vuelta(desde: usize, hasta: usize, mide: usize) -> Option<(usize, usize)> {
    let hasta = hasta.min(mide);
    (hasta > desde + 2).then(|| (desde, hasta - desde))
}

/// MultiTracker.
fn de_mtm(b: &[u8]) -> Res<Raro> {
    let tiras = usize::from(le16(b, 24)?);
    let patrones = usize::from(u8_en(b, 26)?) + 1;
    let ordenes = usize::from(u8_en(b, 27)?) + 1;
    let comentario = usize::from(le16(b, 28)?);
    let (muestras, filas) = (usize::from(u8_en(b, 30)?), 64);
    let canales = usize::from(u8_en(b, 33)?).clamp(1, 32);
    let mut va = 66;
    let mut r = Raro {
        nombre: nombre(trozo(b, 4, 20)?),
        canales,
        pasos: 6,
        pulso: 125,
        lados: trozo(b, 34, canales)?
            .iter()
            .map(|p| (p & 15) * 17)
            .collect(),
        ..Raro::default()
    };
    let mut fichas = Vec::new();
    for _ in 0..muestras {
        let f = trozo(b, va, 37)?;
        va += 37;
        fichas.push(f);
    }
    r.ordenes = trozo(b, va, 128)?[..ordenes.min(128)].to_vec();
    va += 128;
    let tira = trozo(b, va, tiras * 192)?;
    va += tiras * 192;
    let cuales = trozo(b, va, patrones * 64)?;
    va += patrones * 64 + comentario;
    for p in 0..patrones {
        let mut suyo = vec![Casilla::default(); filas * canales];
        for c in 0..canales {
            let n = usize::from(le16(cuales, p * 64 + c * 2)?);
            let Some(t) = n
                .checked_sub(1)
                .and_then(|n| tira.get(n * 192..n * 192 + 192))
            else {
                continue;
            };
            for (fila, x) in t.as_chunks::<3>().0.iter().enumerate() {
                let alto = x[0] >> 2;
                suyo[fila * canales + c] = Casilla {
                    nota: if alto == 0 { 0 } else { nota(alto + DO) },
                    instrumento: (x[0] & 3) << 4 | x[1] >> 4,
                    volumen: 0,
                    efecto: x[1] & 15,
                    cuanto: x[2],
                };
            }
        }
        r.patrones.push(suyo);
    }
    for f in fichas {
        let mide = le32(f, 22)? as usize;
        let (desde, hasta) = (le32(f, 26)? as usize, le32(f, 30)? as usize);
        let bits16 = f[36] & 1 != 0;
        let suya = &b[va.min(b.len())..va.saturating_add(mide).min(b.len())];
        va = va.saturating_add(mide);
        let datos = if bits16 {
            let t = suya.as_chunks::<2>().0;
            t.iter()
                .map(|x| (u16::from_le_bytes(*x) ^ 0x8000) as i16)
                .collect()
        } else {
            de_ocho(suya, true)
        };
        let ancho = 1 + usize::from(bits16);
        r.muestras.push(Muestra {
            nombre: nombre(&f[..22]),
            vuelta: vuelta(desde / ancho, hasta / ancho, datos.len()),
            datos,
            bits16,
            volumen: f[35],
            afina: (f[34] << 4) as i8,
            ..Muestra::default()
        });
    }
    r.repartir();
    Ok(r)
}

/// Scream Tracker 2.
fn de_stm(b: &[u8]) -> Res<Raro> {
    let patrones = usize::from(u8_en(b, 33)?);
    let mut r = Raro {
        nombre: nombre(trozo(b, 0, 20)?),
        canales: 4,
        pasos: u16::from(u8_en(b, 32)? >> 4),
        pulso: 125,
        lados: vec![0x40, 0xC0, 0xC0, 0x40],
        ..Raro::default()
    };
    let mut va = 48 + 31 * 32;
    r.ordenes = trozo(b, va, 128)?
        .iter()
        .take_while(|o| **o < 99)
        .copied()
        .collect();
    va += 128;
    for _ in 0..patrones {
        let mut suyo = Vec::with_capacity(256);
        for _ in 0..256 {
            let n = u8_en(b, va)?;
            // Las casillas vacías ocupan una sola letra.
            if matches!(n, 251..=253) {
                va += 1;
                suyo.push(Casilla {
                    nota: if n == 253 { 97 } else { 0 },
                    ..Casilla::default()
                });
                continue;
            }
            let x = trozo(b, va, 4)?;
            va += 4;
            let v = x[1] & 7 | (x[2] & 0xF0) >> 1;
            let p = x[3];
            let (efecto, cuanto) = match x[2] & 15 {
                1 => (0x0F, p >> 4),
                2 => (0x0B, p),
                3 => (0x0D, p),
                4 => (0x0A, p),
                5 => (2, p),
                6 => (1, p),
                7 => (3, p),
                8 => (4, p),
                9 => (0x1D, p),
                10 => (0, p),
                _ => (0, 0),
            };
            suyo.push(Casilla {
                nota: match n {
                    254 => 97,
                    255 => 0,
                    n => nota((n >> 4) * 12 + (n & 15) + DO),
                },
                instrumento: x[1] >> 3,
                volumen: if v <= 64 { volumen(v) } else { 0 },
                efecto,
                cuanto,
            });
        }
        r.patrones.push(suyo);
    }
    for i in 0..31 {
        let f = trozo(b, 48 + i * 32, 32)?;
        let (donde, mide) = (usize::from(le16(f, 14)?) * 16, usize::from(le16(f, 16)?));
        let (desde, hasta) = (usize::from(le16(f, 18)?), usize::from(le16(f, 20)?));
        let datos = if f[22] == 0 && mide < 4 {
            Vec::new()
        } else {
            de_ocho(
                b.get(donde..(donde + mide).min(b.len()))
                    .unwrap_or_default(),
                false,
            )
        };
        r.muestras.push(Muestra {
            nombre: nombre(&f[..12]),
            vuelta: if hasta == 0xFFFF {
                None
            } else {
                vuelta(desde, hasta, datos.len())
            },
            datos,
            volumen: f[22],
            ritmo: f64::from(le16(f, 24)?),
            ..Muestra::default()
        });
    }
    r.repartir();
    Ok(r)
}

/// Oktalyzer, el de ocho canales del Amiga.
fn de_okt(b: &[u8]) -> Res<Raro> {
    let mut r = Raro {
        canales: 0,
        pasos: 6,
        pulso: 125,
        ..Raro::default()
    };
    let (mut va, mut largo, mut cuerpos) = (8, 128, Vec::new());
    let mut fichas: &[u8] = &[];
    while let (Ok(marca), Ok(mide)) = (trozo(b, va, 4), be32(b, va + 4)) {
        let fin = (va + 8).saturating_add(mide as usize).min(b.len());
        let t = &b[va + 8..fin];
        va = (va + 8).saturating_add(mide as usize);
        match marca {
            b"CMOD" => {
                // Cada canal del Amiga puede partirse en dos.
                for n in 0..4 {
                    let dos = be16(t, n * 2)? != 0;
                    let lado = if n == 0 || n == 3 { 0x40 } else { 0xC0 };
                    r.lados
                        .extend(std::iter::repeat_n(lado, 1 + usize::from(dos)));
                }
                r.canales = r.lados.len();
            }
            b"SAMP" => fichas = t,
            b"SPEE" => r.pasos = be16(t, 0)?,
            b"PLEN" => largo = usize::from(be16(t, 0)?),
            b"PATT" => r.ordenes = t[..largo.min(t.len()).min(128)].to_vec(),
            b"PBOD" if r.canales > 0 => {
                let filas = usize::from(be16(t, 0)?).clamp(1, 256);
                let mut suyo = vec![Casilla::default(); filas * r.canales];
                for (c, x) in suyo.iter_mut().zip(t[2..].as_chunks::<4>().0) {
                    *c = casilla_okt(x);
                }
                r.patrones.push(suyo);
            }
            b"SBOD" => cuerpos.push(t),
            _ => {}
        }
    }
    let mut cuerpos = cuerpos.into_iter();
    for f in fichas.as_chunks::<32>().0.iter().take(36) {
        let mide = be32(f, 20)? as usize;
        let suya = if mide == 0 {
            &[]
        } else {
            cuerpos.next().unwrap_or_default()
        };
        let datos = de_ocho(&suya[..mide.min(suya.len())], false);
        let (desde, cuanto) = (usize::from(be16(f, 24)?) * 2, usize::from(be16(f, 26)?) * 2);
        r.muestras.push(Muestra {
            nombre: nombre(&f[..20]),
            vuelta: vuelta(desde, desde + cuanto, datos.len()),
            datos,
            volumen: be16(f, 28)?.min(64) as u8,
            ..Muestra::default()
        });
    }
    if r.patrones.is_empty() {
        return Err(Falla::Danado);
    }
    r.repartir();
    Ok(r)
}

fn casilla_okt(x: &[u8; 4]) -> Casilla {
    let p = x[3];
    let (efecto, cuanto) = match x[2] {
        1 => (2, p),
        2 => (1, p),
        10..=12 => (0, p),
        13 => (0x0E, 0x20 | p.min(15)),
        25 => (0x0B, p),
        28 => (0x0F, p & 31),
        30 => (0x0E, 0x10 | p.min(15)),
        31 => match p {
            0..=0x40 => (0x0C, p),
            0x41..=0x50 => (0x0A, (p - 0x40) & 15),
            0x51..=0x60 => (0x0A, ((p - 0x50) & 15) << 4),
            0x61..=0x70 => (0x0E, 0xB0 | (p - 0x60) & 15),
            0x71..=0x80 => (0x0E, 0xA0 | (p - 0x70) & 15),
            _ => (0, 0),
        },
        _ => (0, 0),
    };
    let suena = (1..=36).contains(&x[0]);
    Casilla {
        nota: if suena { x[0] + 36 } else { 0 },
        instrumento: if suena { x[1] + 1 } else { 0 },
        volumen: 0,
        efecto,
        cuanto,
    }
}

/// Composer 669, de PC.
fn de_669(b: &[u8]) -> Res<Raro> {
    const CABECERA: usize = 0x1F1;
    let (muestras, patrones) = (usize::from(u8_en(b, 0x6E)?), usize::from(u8_en(b, 0x6F)?));
    if muestras > 64 || patrones > 128 {
        return Err(Falla::NoEs);
    }
    let mut r = Raro {
        nombre: nombre(trozo(b, 2, 36)?),
        canales: 8,
        ordenes: trozo(b, 0x71, 128)?
            .iter()
            .take_while(|o| **o < 128)
            .copied()
            .collect(),
        pasos: 4,
        pulso: 78,
        lados: [0x30, 0xD0].repeat(4),
        ..Raro::default()
    };
    let (ritmos, cortes) = (trozo(b, 0xF1, 128)?, trozo(b, 0x171, 128)?);
    let mut va = CABECERA + muestras * 25;
    for p in 0..patrones {
        let t = trozo(b, va, 1536)?;
        va += 1536;
        let mut suyo: Vec<Casilla> = t
            .as_chunks::<3>()
            .0
            .iter()
            .map(|x| {
                let v = x[1] & 15;
                let p = x[2] & 15;
                let (efecto, cuanto) = match (x[2], x[2] >> 4) {
                    (0xFF, _) => (0, 0),
                    (_, 0) => (1, p),
                    (_, 1) => (2, p),
                    (_, 2) => (3, p),
                    (_, 3) => (0x0E, 0x10 | p),
                    (_, 4) => (4, p << 4 | 1),
                    (_, 5) if p > 0 => (0x0F, p),
                    _ => (0, 0),
                };
                Casilla {
                    nota: if x[0] < 0xFE {
                        nota((x[0] >> 2) + DO)
                    } else {
                        0
                    },
                    instrumento: if x[0] < 0xFE {
                        ((x[0] & 3) << 4 | x[1] >> 4) + 1
                    } else {
                        0
                    },
                    volumen: if x[0] < 0xFF {
                        volumen((u16::from(v) * 64 / 15) as u8)
                    } else {
                        0
                    },
                    efecto,
                    cuanto,
                }
            })
            .collect();
        // El ritmo de cada patrón y dónde se corta van aparte: se ponen donde haya sitio.
        poner_en_fila(&mut suyo[..8], 0x0F, ritmos[p].clamp(1, 31));
        if cortes[p] < 63 {
            let fila = usize::from(cortes[p]) * 8;
            poner_en_fila(&mut suyo[fila..fila + 8], 0x0D, 0);
        }
        r.patrones.push(suyo);
    }
    for i in 0..muestras {
        let f = trozo(b, CABECERA + i * 25, 25)?;
        let mide = le32(f, 13)? as usize;
        let (desde, hasta) = (le32(f, 17)? as usize, le32(f, 21)? as usize);
        let datos = de_ocho(
            &b[va.min(b.len())..va.saturating_add(mide).min(b.len())],
            true,
        );
        va = va.saturating_add(mide);
        r.muestras.push(Muestra {
            nombre: nombre(&f[..13]),
            vuelta: if hasta > mide {
                None
            } else {
                vuelta(desde, hasta, datos.len())
            },
            datos,
            volumen: 64,
            ..Muestra::default()
        });
    }
    r.repartir();
    Ok(r)
}
