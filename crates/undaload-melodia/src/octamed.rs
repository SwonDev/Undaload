//! Módulos de MED y OctaMED, del Amiga: además de grabaciones llevan sonidos sintéticos, con un pequeño programa que
//! mueve el volumen y otro que cambia la onda. La lectura y lo que hace cada orden siguen a `libxmp` (MIT).

use std::collections::HashSet;

use crate::bytes::{be16, be32, nombre, trozo, u8_en};
use crate::{Cartel, Falla, Maquina, Pista, Res};

const RITMO: u32 = 44_100;
/// El chip de sonido de un Amiga europeo y, en los que ya mezcla el programa, el do central de los PC.
const RELOJ: f64 = 3_546_895.0;
const RELOJ_MEZCLA: f64 = 3_579_364.0;
/// Lo que cuesta, en cincuentavos de segundo, cada unidad de tempo.
const POR_TEMPO: f64 = 709_379.0 / 474_326.0;
const MAX_CANALES: usize = 64;
const MAX_CANCIONES: usize = 64;
/// Entre todas las grabaciones, ya abiertas.
const MAX_MUESTRAS: usize = 96 << 20;
/// Las órdenes de una casilla: la suya y las de las páginas de más.
const ORDENES: usize = 4;
const SENO: [i32; 32] = [
    0, 49, 97, 141, 180, 212, 235, 250, 255, 250, 235, 212, 180, 141, 97, 49, 0, -49, -97, -141,
    -180, -212, -235, -250, -255, -250, -235, -212, -180, -141, -97, -49,
];
/// Los tempos del 1 al 10, que imitan los de Soundtracker, y los de ocho canales.
const TEMPOS: [u8; 10] = [195, 97, 65, 49, 39, 32, 28, 24, 22, 20];
const TEMPOS_8: [u8; 10] = [179, 164, 152, 141, 131, 123, 116, 110, 104, 99];
/// De las grabaciones por octavas: cuántas lleva cada tipo, cuál toca en cada octava y cuánto se sube.
const OCTAVAS: [usize; 6] = [5, 3, 2, 4, 6, 7];
const CUAL_OCTAVA: [[u8; 9]; 6] = [
    [1, 1, 1, 0, 0, 0, 0, 0, 0],
    [2, 2, 2, 2, 2, 2, 1, 1, 0],
    [3, 3, 3, 2, 2, 2, 1, 1, 0],
    [4, 4, 4, 3, 2, 2, 1, 1, 0],
    [5, 5, 5, 5, 4, 3, 2, 1, 0],
    [6, 6, 6, 6, 5, 4, 3, 2, 1],
];
const SUBE_OCTAVA: [[i8; 9]; 6] = [
    [12, 12, 12, 0, 0, 0, 0, 0, 0],
    [12, 12, 12, 12, 12, 12, 0, 0, -12],
    [12, 12, 12, 0, 0, 0, -12, -12, -24],
    [24, 24, 24, 12, 0, 0, -12, -24, -36],
    [12, 12, 12, 12, 0, -12, -24, -36, -48],
    [12, 12, 12, 12, 0, -12, -24, -36, -48],
];

pub fn lo_es(cabeza: &[u8]) -> bool {
    matches!(
        cabeza.get(..4),
        Some(b"MMD0" | b"MMD1" | b"MMD2" | b"MMD3" | b"MMDC")
    )
}

#[derive(Clone, Copy, Default)]
struct Casilla {
    nota: u8,
    instrumento: u8,
    ordenes: [(u8, u8); ORDENES],
}

struct Bloque {
    canales: usize,
    filas: usize,
    casillas: Vec<Casilla>,
}

#[derive(Default)]
struct Grabacion {
    datos: Vec<i16>,
    /// Desde dónde y hasta dónde se repite.
    vuelta: Option<(usize, usize)>,
    /// Al llegar al final vuelve hacia atrás.
    vaiven: bool,
}

/// Lo que mueve un sonido sintético.
struct Sintetico {
    volumen: Vec<u8>,
    onda: Vec<u8>,
    volumen_cada: u8,
    onda_cada: u8,
}

#[derive(Default)]
struct Instrumento {
    volumen: u8,
    sube: i32,
    /// En octavos de semitono.
    afina: i32,
    aguanta: u8,
    decae: u8,
    /// Cuál es la nota «por defecto» de los nuevos.
    nota: u8,
    grabaciones: Vec<Grabacion>,
    /// Las octavas que cubre una grabación, contadas desde el do más grave.
    octavas: Option<usize>,
    /// Qué tipo de los que llevan una grabación por octava.
    por_octavas: Option<usize>,
    sintetico: Option<Sintetico>,
}

struct Cancion {
    orden: Vec<u16>,
    bloques: Vec<Bloque>,
    instrumentos: Vec<Instrumento>,
    canales: usize,
    tempo: u16,
    pasos: u8,
    /// Los volúmenes se escriben en hexadecimal.
    hexadecimal: bool,
    /// Los resbalones se mueven en todos los pasos, y no en todos menos el primero.
    en_todos: bool,
    ocho: bool,
    /// Pulsos por fila, si el tempo va en pulsos por minuto.
    pulsos: Option<u8>,
    sube: i32,
    volumen: i32,
    volumenes: Vec<u8>,
    lados: Vec<i32>,
    reloj: f64,
}

/// Dónde empieza cada canción: la primera, y las que vayan detrás.
fn canciones(b: &[u8]) -> Vec<usize> {
    let mut suyas = vec![0];
    while suyas.len() < MAX_CANCIONES {
        let esta = suyas[suyas.len() - 1];
        let otra = be32(b, esta + 32)
            .ok()
            .filter(|d| *d != 0)
            .and_then(|d| be32(b, d as usize).ok())
            .map_or(0, |d| d as usize);
        let sirve = b.get(otra..).is_some_and(lo_es);
        if otra == 0 || !sirve || suyas.contains(&otra) {
            break;
        }
        suyas.push(otra);
    }
    suyas
}

fn titulo_de(b: &[u8], desde: usize) -> String {
    let suyo = || -> Res<String> {
        let mas = be32(b, desde + 32)? as usize;
        if mas == 0 {
            return Ok(String::new());
        }
        let (donde, mide) = (be32(b, mas + 44)? as usize, be32(b, mas + 48)? as usize);
        Ok(nombre(trozo(b, donde, mide.min(200))?))
    };
    suyo().unwrap_or_default()
}

pub fn cartel(b: &[u8]) -> Res<Cartel> {
    let suyas = canciones(b);
    // Que se sepa ya si está roto.
    leer(b, 0)?;
    Ok(Cartel {
        formato: "Música de OctaMED".to_owned(),
        pistas: suyas
            .iter()
            .map(|d| Pista {
                titulo: titulo_de(b, *d),
                ..Pista::default()
            })
            .collect(),
        ..Cartel::default()
    })
}

fn leer(b: &[u8], desde: usize) -> Res<Cancion> {
    let version = match trozo(b, desde, 4)?[3] {
        b'C' => 0,
        v => v - b'0',
    };
    let comprimida = b[desde + 3] == b'C';
    let en = |i: usize| be32(b, desde + i).map(|d| d as usize);
    let (c, bloques, muestras, mas) = (en(8)?, en(16)?, en(24)?, en(32)?);
    let s = trozo(b, c, 788)?;
    let cuantos = usize::from(s[787]).min(63);
    let numero_de_bloques = usize::from(be16(s, 504)?);
    let largo = usize::from(be16(s, 506)?);
    let (marcas, marcas2) = (s[767], s[768]);
    let nuevo = version >= 2;
    let (mut volumenes, mut lados) = (s[770..786].to_vec(), Vec::new());
    let mut orden = Vec::new();
    if nuevo {
        volumenes.clear();
        let (tabla, partes) = (be32(s, 508)? as usize, be32(s, 512)? as usize);
        for n in 0..largo.min(256) {
            // Sin tabla de partes, la primera lista.
            let cual = if partes == 0 {
                0
            } else {
                be16(b, partes + n * 2)?
            };
            let lista = be32(b, tabla + usize::from(cual) * 4)? as usize;
            for i in 0..usize::from(be16(b, lista + 40)?).min(1024) {
                orden.push(be16(b, lista + 42 + i * 2)?);
            }
        }
        // Las órdenes de parar y de saltar, que llevan el bit más alto, no son bloques.
        orden.retain(|o| *o < 0x8000);
        let canales = usize::from(be16(s, 520)?).min(MAX_CANALES);
        let (suben, caen) = (be32(s, 516)? as usize, be32(s, 524)? as usize);
        if suben != 0 {
            volumenes = trozo(b, suben, canales)?.to_vec();
        }
        if caen != 0 {
            let t = trozo(b, caen, canales)?;
            lados = t.iter().map(|v| (i32::from(*v as i8) + 16) * 8).collect();
        } else if marcas2 & 0x80 != 0 && be32(s, 528)? & 1 == 0 {
            lados = vec![128; canales];
        }
    } else {
        orden.extend(s[508..764].iter().take(largo).map(|o| u16::from(*o)));
    }
    let mut m = Cancion {
        orden,
        bloques: Vec::new(),
        instrumentos: Vec::new(),
        canales: 0,
        tempo: be16(s, 764)?,
        pasos: s[769].clamp(1, 32),
        hexadecimal: marcas & 0x10 != 0,
        en_todos: marcas & 0x20 == 0,
        ocho: marcas & 0x40 != 0,
        pulsos: (marcas2 & 0x20 != 0).then_some((marcas2 & 31) + 1),
        sube: (s[766] as i8).into(),
        volumen: s[786].min(64).into(),
        volumenes,
        lados,
        reloj: if marcas2 & 0x80 != 0 {
            RELOJ_MEZCLA
        } else {
            RELOJ
        },
    };
    for n in 0..numero_de_bloques.min(4096) {
        let d = be32(b, bloques + n * 4)? as usize;
        m.bloques.push(bloque(b, d, version, comprimida)?);
    }
    m.canales = m.bloques.iter().map(|x| x.canales).max().unwrap_or(0);
    if m.canales == 0 || m.canales > MAX_CANALES || m.orden.is_empty() {
        return Err(Falla::Danado);
    }
    let fichas = if mas == 0 {
        (0, 0, 0)
    } else {
        let mide = be16(b, mas + 10)?.into();
        (be32(b, mas + 4)? as usize, be16(b, mas + 8)?.into(), mide)
    };
    let mut queda = MAX_MUESTRAS;
    for n in 0..cuantos {
        let d = be32(b, muestras + n * 4)? as usize;
        let suya: &[u8] = if n < fichas.1 && fichas.0 != 0 {
            trozo(b, fichas.0 + n * fichas.2, fichas.2)?
        } else {
            &[]
        };
        let i = instrumento(b, d, &s[n * 8..n * 8 + 8], suya, version, &mut queda)?;
        m.instrumentos.push(i);
    }
    Ok(m)
}

fn bloque(b: &[u8], d: usize, version: u8, comprimida: bool) -> Res<Bloque> {
    if d == 0 {
        return Ok(Bloque {
            canales: 0,
            filas: 1,
            casillas: Vec::new(),
        });
    }
    let (canales, filas, desde, ancho) = if version == 0 {
        (u8_en(b, d)?.into(), u8_en(b, d + 1)?.into(), d + 2, 3)
    } else {
        (be16(b, d)?.into(), be16(b, d + 2)?.into(), d + 8, 4)
    };
    let filas: usize = filas;
    let filas = filas + 1;
    let canales: usize = canales;
    let mide = canales * filas * ancho;
    let abierto;
    let datos = if comprimida {
        abierto = sin_ceros(b.get(desde..).unwrap_or_default(), mide)?;
        &abierto
    } else {
        trozo(b, desde, mide)?
    };
    let mut casillas: Vec<Casilla> = datos
        .chunks_exact(ancho)
        .map(|x| {
            let mut c = Casilla::default();
            if version == 0 {
                c.nota = x[0] & 0x3F;
                c.instrumento = x[1] >> 4 | (x[0] & 0x80) >> 3 | (x[0] & 0x40) >> 1;
                c.ordenes[0] = (x[1] & 15, x[2]);
            } else {
                c.nota = x[0] & 0x7F;
                c.instrumento = x[1] & 0x3F;
                c.ordenes[0] = (x[2], x[3]);
            }
            c
        })
        .collect();
    let mas = if version == 0 {
        0
    } else {
        be32(b, d + 4)? as usize
    };
    // Las páginas de órdenes de más: si algo falla, suena lo demás.
    let mut paginas = || -> Res<()> {
        let tabla = be32(b, mas + 12)? as usize;
        if tabla == 0 {
            return Ok(());
        }
        for n in 0..usize::from(be16(b, tabla)?).min(ORDENES - 1) {
            let pagina = be32(b, tabla + 4 + n * 4)? as usize;
            let t = trozo(b, pagina, canales * filas * 2)?;
            for (c, x) in casillas.iter_mut().zip(t.as_chunks::<2>().0) {
                c.ordenes[n + 1] = (x[0], x[1]);
            }
        }
        Ok(())
    };
    if mas != 0 {
        let _ = paginas();
    }
    Ok(Bloque {
        canales,
        filas,
        casillas,
    })
}

/// Los de MMDC llevan los ceros contados.
fn sin_ceros(b: &[u8], mide: usize) -> Res<Vec<u8>> {
    let mut sale = Vec::with_capacity(mide);
    let mut va = 0;
    while sale.len() < mide {
        let n = usize::from(u8_en(b, va)?);
        va += 1;
        if n & 0x80 != 0 {
            sale.resize((sale.len() + 256 - n).min(mide), 0);
        } else {
            let n = (n + 1).min(mide - sale.len());
            sale.extend(trozo(b, va, n)?);
            va += n;
        }
    }
    Ok(sale)
}

fn instrumento(
    b: &[u8],
    d: usize,
    s: &[u8],
    ficha: &[u8],
    version: u8,
    queda: &mut usize,
) -> Res<Instrumento> {
    let f = |i: usize| ficha.get(i).copied().unwrap_or(0);
    let mut i = Instrumento {
        volumen: s[6].min(64),
        sube: (s[7] as i8).into(),
        afina: (f(3) as i8).clamp(-8, 7).into(),
        aguanta: f(0),
        decae: f(1),
        nota: f(4),
        ..Instrumento::default()
    };
    if d == 0 {
        return Ok(i);
    }
    let (mut vuelta, mut vaiven) = (be16(s, 2)? > 1, false);
    let (mut desde, mut cuanto) = (usize::from(be16(s, 0)?) * 2, usize::from(be16(s, 2)?) * 2);
    if version >= 2 && ficha.len() >= 8 {
        (vuelta, vaiven) = (f(5) & 1 != 0, f(5) & 8 != 0);
        if f(5) & 4 != 0 {
            i.volumen = 0;
        }
        if version >= 3 && ficha.len() >= 18 {
            (desde, cuanto) = (be32(ficha, 10)? as usize, be32(ficha, 14)? as usize);
        }
    }
    let (mide, tipo) = (be32(b, d)? as usize, be16(b, d + 4)?);
    let datos = d + 6;
    let mut gastar = |n: usize| {
        *queda = queda.checked_sub(n).ok_or(Falla::Demasiado)?;
        Ok::<_, Falla>(())
    };
    let repite = |desde: usize, cuanto: usize, hay: usize| {
        let hasta = desde.saturating_add(cuanto).min(hay);
        (vuelta && hasta > desde + 1).then_some((desde, hasta))
    };
    match tipo {
        // Sintético o, si lleva también una grabación, híbrido.
        0xFFFF | 0xFFFE => {
            let hibrido = tipo == 0xFFFE;
            let ondas = be16(b, d + 20)?;
            if ondas == 0xFFFF {
                return Ok(i);
            }
            let (de_volumen, de_onda) = (be16(b, d + 14)?.into(), be16(b, d + 16)?.into());
            if ondas > 64 || de_volumen > 128 || de_onda > 128 {
                return Err(Falla::Danado);
            }
            i.sintetico = Some(Sintetico {
                volumen: trozo(b, d + 22, de_volumen)?.to_vec(),
                onda: trozo(b, d + 150, de_onda)?.to_vec(),
                volumen_cada: u8_en(b, d + 18)?,
                onda_cada: u8_en(b, d + 19)?,
            });
            for n in 0..usize::from(ondas) {
                let donde = d + be32(b, d + 278 + n * 4)? as usize;
                let g = if hibrido && n == 0 {
                    let mide = be32(b, donde)? as usize;
                    gastar(mide)?;
                    Grabacion {
                        datos: de_ocho(trozo(b, donde + 6, mide)?),
                        vuelta: repite(desde, cuanto, mide),
                        vaiven,
                    }
                } else {
                    let mide = usize::from(be16(b, donde)?) * 2;
                    gastar(mide)?;
                    Grabacion {
                        datos: de_ocho(trozo(b, donde + 2, mide)?),
                        vuelta: (mide > 0).then_some((0, mide)),
                        vaiven: false,
                    }
                };
                i.grabaciones.push(g);
            }
        }
        1..=6 => {
            let cuantas = OCTAVAS[usize::from(tipo) - 1];
            i.por_octavas = Some(cuantas - 2);
            let (mut va, mut mide) = (datos, mide / ((1 << cuantas) - 1));
            for _ in 0..cuantas {
                gastar(mide)?;
                let t = trozo(b, va, mide)?;
                va += mide;
                i.grabaciones.push(Grabacion {
                    datos: de_ocho(t),
                    vuelta: repite(desde, cuanto, mide),
                    vaiven,
                });
                (mide, desde, cuanto) =
                    (mide * 2, desde.saturating_mul(2), cuanto.saturating_mul(2));
            }
        }
        _ if matches!(tipo & !0x38, 0 | 7) => {
            let suelta = tipo & 7 == 7;
            if version >= 3 || suelta {
                i.sube -= 24;
            }
            if version < 3 {
                i.octavas = Some(if suelta { 5 } else { 3 });
            }
            let ancho = 1 + usize::from(tipo & 0x10 != 0);
            // Las de dos canales van uno detrás de otro: se oyen juntos.
            let canales = 1 + usize::from(tipo & 0x20 != 0);
            let hay = b.len().saturating_sub(datos) / canales;
            let mide = mide.min(hay) / ancho;
            gastar(mide)?;
            let leer = |t: &[u8]| {
                if ancho == 1 {
                    de_ocho(t)
                } else {
                    let t = t.as_chunks::<2>().0;
                    t.iter().map(|x| i16::from_be_bytes(*x)).collect()
                }
            };
            let mut suyos = leer(trozo(b, datos, mide * ancho)?);
            if canales == 2 {
                let otro = leer(trozo(b, datos + mide * ancho, mide * ancho)?);
                for (a, b) in suyos.iter_mut().zip(otro) {
                    *a = ((i32::from(*a) + i32::from(b)) / 2) as i16;
                }
            }
            i.grabaciones.push(Grabacion {
                datos: suyos,
                vuelta: repite(desde, cuanto, mide),
                vaiven,
            });
        }
        _ => {}
    }
    Ok(i)
}

fn de_ocho(b: &[u8]) -> Vec<i16> {
    b.iter().map(|v| i16::from(*v as i8) << 8).collect()
}

/// Por dónde van los dos programas de un sonido sintético.
#[derive(Default)]
struct Programa {
    va: usize,
    cada: u8,
    falta: u8,
    espera: u8,
    /// Lo que mueve cada vez: el volumen o el tono.
    paso: i32,
}

#[derive(Default)]
struct Voz {
    instrumento: Option<usize>,
    grabacion: usize,
    va: f64,
    atras: bool,
    suena: bool,
    periodo: f64,
    /// La nota, en semitonos desde el do más grave, sin contar cómo se afina.
    nota: i32,
    afina: i32,
    hasta: f64,
    resbala: f64,
    volumen: i32,
    vibrato_fase: i32,
    vibrato: (i32, i32),
    tremolo_fase: i32,
    tremolo: (i32, i32),
    /// Lo que añaden este paso.
    tiembla: f64,
    tiembla_volumen: i32,
    arpegio: i32,
    lado: i32,
    aguanta: Option<i32>,
    decae: i32,
    sigue_aguantando: bool,
    pendiente: Option<(Casilla, u8)>,
    // Del sintético.
    volumen_suyo: i32,
    de_volumen: Programa,
    de_onda: Programa,
    periodo_base: f64,
    envuelve: Option<(usize, bool)>,
    envuelve_va: usize,
    arpegio_desde: usize,
    arpegio_va: usize,
    temblor: (i32, i32),
    temblor_fase: i32,
}

struct Med {
    c: Cancion,
    voces: Vec<Voz>,
    posicion: usize,
    fila: usize,
    paso: u8,
    pasos: u8,
    /// Veces que falta repetir la fila.
    repite: u8,
    vuelta: (usize, u8),
    salta: Option<(usize, usize)>,
    vistas: HashSet<(usize, usize)>,
    por_segundo: f64,
    faltan: f64,
    acabada: bool,
}

pub fn maquina(b: &[u8], cual: usize) -> Res<Box<dyn Maquina>> {
    let desde = *canciones(b).get(cual).ok_or(Falla::NoEs)?;
    let c = leer(b, desde)?;
    let voces = (0..c.canales)
        .map(|n| Voz {
            // Como caen los cuatro canales de un Amiga.
            lado: *c
                .lados
                .get(n)
                .unwrap_or(&if matches!(n % 4, 0 | 3) { 0x40 } else { 0xC0 }),
            ..Voz::default()
        })
        .collect();
    let mut m = Med {
        por_segundo: 50.0,
        pasos: c.pasos,
        voces,
        c,
        posicion: 0,
        fila: 0,
        paso: 0,
        repite: 0,
        vuelta: (0, 0),
        salta: None,
        vistas: HashSet::from([(0, 0)]),
        faltan: 0.0,
        acabada: false,
    };
    m.poner_tempo(m.c.tempo.into());
    Ok(Box::new(m))
}

/// El periodo de una nota contada en semitonos.
fn periodo(nota: i32, octavos: i32) -> f64 {
    856.0 * 2_f64.powf(-(f64::from(nota) + f64::from(octavos) / 8.0) / 12.0)
}

impl Med {
    fn poner_tempo(&mut self, t: usize) {
        if t == 0 {
            return;
        }
        self.por_segundo = if self.c.ocho {
            f64::from(TEMPOS_8[t.min(10) - 1]) * 0.4
        } else if let Some(p) = self.c.pulsos {
            t as f64 * f64::from(p) / 10.0
        } else if t <= 10 {
            f64::from(TEMPOS[t - 1]) * POR_TEMPO
        } else {
            t as f64 * POR_TEMPO
        }
        .clamp(1.0, 2000.0);
    }

    fn bloque(&self) -> Option<&Bloque> {
        let cual = *self.c.orden.get(self.posicion)?;
        self.c.bloques.get(usize::from(cual))
    }

    fn casilla(&self, fila: usize, canal: usize) -> Option<Casilla> {
        let b = self.bloque()?;
        if canal >= b.canales || fila >= b.filas {
            return None;
        }
        b.casillas.get(fila * b.canales + canal).copied()
    }

    /// Pone una nota a sonar, o solo dice a dónde hay que resbalar.
    fn tocar(&mut self, n: usize, c: &Casilla, resbala: bool) {
        let v = &mut self.voces[n];
        let cual = usize::from(c.instrumento).checked_sub(1);
        if let Some(cual) = cual.filter(|i| *i < self.c.instrumentos.len()) {
            v.volumen = self.c.instrumentos[cual].volumen.into();
            if c.nota != 0 && !resbala {
                v.instrumento = Some(cual);
            }
        }
        let Some(i) = v.instrumento.map(|i| &self.c.instrumentos[i]) else {
            return;
        };
        if c.nota == 0 {
            return;
        }
        let mut nota = i32::from(c.nota) - 1;
        if self.c.reloj == RELOJ_MEZCLA && c.nota == 1 {
            nota = i32::from(i.nota.checked_sub(1).unwrap_or(53));
        }
        nota += self.c.sube;
        let (mut grabacion, mut sube) = (0, i.sube);
        if let Some(tipo) = i.por_octavas {
            let octava = (nota / 12 + 1).clamp(0, 8) as usize;
            grabacion = CUAL_OCTAVA[tipo][octava].into();
            sube += i32::from(SUBE_OCTAVA[tipo][octava]) - 12;
        } else if i.sintetico.is_some() {
            sube -= 24;
        } else if let Some(o) = i.octavas {
            // El Amiga no llega más arriba: suena la de abajo.
            while nota >= 12 * o as i32 {
                nota -= 12;
            }
        }
        let nota = nota + sube;
        if resbala && v.suena {
            v.hasta = periodo(nota, i.afina);
            return;
        }
        (v.nota, v.afina) = (nota, i.afina);
        v.periodo = periodo(nota, i.afina);
        (v.hasta, v.periodo_base) = (v.periodo, v.periodo);
        (v.grabacion, v.va, v.atras) = (grabacion, 0.0, false);
        v.suena = !i.grabaciones.is_empty();
        (v.vibrato_fase, v.tremolo_fase) = (0, 0);
        v.aguanta = (i.aguanta > 0).then_some(i.aguanta.into());
        v.decae = i.decae.into();
        v.volumen_suyo = 64;
        if let Some(s) = &i.sintetico {
            v.de_volumen = Programa {
                cada: s.volumen_cada,
                ..Programa::default()
            };
            v.de_onda = Programa {
                cada: s.onda_cada,
                ..Programa::default()
            };
            (v.envuelve, v.envuelve_va) = (None, 0);
            (v.arpegio_desde, v.arpegio_va) = (0, 0);
            (v.temblor, v.temblor_fase) = ((0, 0), 0);
        }
    }

    fn leer_fila(&mut self) {
        // Al repetir la fila se repiten las órdenes, no las notas.
        let repetida = self.repite > 0;
        for n in 0..self.voces.len() {
            let Some(c) = self.casilla(self.fila, n) else {
                continue;
            };
            let sigue = self.casilla(self.fila + 1, n).unwrap_or_default();
            let v = &mut self.voces[n];
            v.pendiente = None;
            v.sigue_aguantando = sigue.nota == 0 && sigue.instrumento != 0
                || sigue.nota != 0 && sigue.ordenes.iter().any(|o| o.0 == 3);
            let resbala = c.ordenes.iter().any(|o| matches!(o.0, 3 | 5));
            let tarde = c.ordenes.iter().find_map(|o| match o {
                (0x0F, 0xF2) => Some(3),
                (0x1F, p) if p >> 4 != 0 => Some(p >> 4),
                _ => None,
            });
            if let Some(t) = tarde.filter(|t| c.nota != 0 && *t < self.pasos) {
                v.pendiente = Some((c, t));
            } else if !repetida {
                self.tocar(n, &c, resbala);
            }
            for o in c.ordenes {
                self.orden(n, o, &c);
            }
        }
    }

    /// Lo que hace una orden al leer la fila.
    fn orden(&mut self, n: usize, (que, con): (u8, u8), c: &Casilla) {
        let hexadecimal = self.c.hexadecimal;
        let v = &mut self.voces[n];
        let (alto, bajo) = (i32::from(con >> 4), i32::from(con & 15));
        match que {
            3 if con != 0 => v.resbala = con.into(),
            4 | 0x14 => {
                let hondo = if que == 4 { bajo * 2 } else { bajo };
                if alto != 0 {
                    v.vibrato.0 = alto;
                }
                if hondo != 0 {
                    v.vibrato.1 = hondo;
                }
            }
            7 => {
                if alto != 0 {
                    v.tremolo.0 = alto;
                }
                if bajo != 0 {
                    v.tremolo.1 = bajo;
                }
            }
            8 if c.nota != 0 => {
                v.aguanta = (bajo > 0).then_some(bajo);
                v.decae = alto;
            }
            9 if (1..=0x20).contains(&con) => self.pasos = con,
            0x0B => self.salta = Some((con.into(), 0)),
            0x0C => {
                let p = con & 0x7F;
                let p = if hexadecimal {
                    p
                } else {
                    (p >> 4) * 10 + (p & 15)
                };
                v.volumen = p.min(64).into();
            }
            0x0E => v.de_onda.va = con.into(),
            0x0F => match con {
                0 => self.salta = Some((self.posicion + 1, 0)),
                1..=0xF0 => self.poner_tempo(con.into()),
                0xFE => self.acabada = true,
                0xFF => v.suena = false,
                _ => {}
            },
            0x11 | 0x12 => {
                let p = f64::from(con);
                v.periodo += if que == 0x11 { -p } else { p };
            }
            0x15 if v.suena => {
                v.afina = (con as i8).clamp(-8, 7).into();
                v.periodo = periodo(v.nota, v.afina);
            }
            0x16 => {
                if con == 0 {
                    self.vuelta.0 = self.fila;
                } else if self.vuelta.1 == 0 {
                    self.vuelta.1 = con;
                    self.salta = Some((usize::MAX, self.vuelta.0));
                } else {
                    self.vuelta.1 -= 1;
                    if self.vuelta.1 > 0 {
                        self.salta = Some((usize::MAX, self.vuelta.0));
                    }
                }
            }
            0x19 if c.nota != 0 => v.va = f64::from(con) * 256.0,
            0x1A => v.volumen = (v.volumen + i32::from(con)).min(64),
            0x1B => v.volumen = (v.volumen - i32::from(con)).max(0),
            0x1D => self.salta = Some((self.posicion + 1, con.into())),
            0x1E if self.repite == 0 && con > 0 => self.repite = con.saturating_add(1),
            0x20 if con == 0 && c.nota != 0 => {
                let g = v.instrumento.and_then(|i| self.c.instrumentos.get(i));
                let mide = g.and_then(|i| i.grabaciones.get(v.grabacion));
                v.va = mide.map_or(0.0, |g| g.datos.len().saturating_sub(1) as f64);
                v.atras = true;
            }
            0x2E if con >= 0xF0 || con <= 0x10 => {
                v.lado = ((i32::from(con as i8) + 16) * 8).min(255);
            }
            _ => {}
        }
    }

    /// Lo que se mueve en cada paso de una fila.
    fn mover(&mut self, n: usize) {
        let (paso, en_todos) = (self.paso, self.c.en_todos);
        let c = self.casilla(self.fila, n).unwrap_or_default();
        if let Some((c, cuando)) = self.voces[n].pendiente
            && cuando == paso
        {
            self.voces[n].pendiente = None;
            self.tocar(n, &c, false);
            // El volumen que pida va con la nota.
            for o in c.ordenes.into_iter().filter(|o| o.0 == 0x0C) {
                self.orden(n, o, &c);
            }
        }
        let toca = paso > 0 || en_todos;
        let v = &mut self.voces[n];
        (v.tiembla, v.tiembla_volumen, v.arpegio) = (0.0, 0, 0);
        for (que, con) in c.ordenes {
            let (alto, bajo) = (i32::from(con >> 4), i32::from(con & 15));
            match que {
                0 if con != 0 => v.arpegio = [0, alto, bajo][usize::from(paso % 3)],
                1 if toca => v.periodo -= f64::from(con),
                2 if toca => v.periodo += f64::from(con),
                4 | 6 | 0x14 => {
                    let onda = SENO[(v.vibrato_fase as usize >> 1) & 31];
                    v.tiembla = f64::from(onda * v.vibrato.1) / 128.0;
                    if paso > 0 {
                        v.vibrato_fase = (v.vibrato_fase + v.vibrato.0) & 63;
                    }
                }
                7 => {
                    let onda = SENO[(v.tremolo_fase as usize >> 1) & 31];
                    v.tiembla_volumen = (onda * v.tremolo.1) >> 6;
                    if paso > 0 {
                        v.tremolo_fase = (v.tremolo_fase + v.tremolo.0) & 63;
                    }
                }
                0x18 if paso == con => v.volumen = 0,
                0x0F if con == 0xF1 && paso == 3 || con == 0xF3 && paso > 0 && paso % 2 == 0 => {
                    (v.va, v.atras) = (0.0, false);
                }
                0x1F if c.nota != 0 && bajo > 0 => {
                    let desde = con >> 4;
                    if paso > desde && i32::from(paso - desde) % bajo == 0 {
                        (v.va, v.atras) = (0.0, false);
                    }
                }
                _ => {}
            }
            if matches!(que, 3 | 5) && toca && v.hasta > 0.0 {
                v.periodo = if v.periodo < v.hasta {
                    (v.periodo + v.resbala).min(v.hasta)
                } else {
                    (v.periodo - v.resbala).max(v.hasta)
                };
            }
            if matches!(que, 5 | 6 | 0x0D) && toca {
                let mas = if alto != 0 { alto } else { -bajo };
                v.volumen = (v.volumen + mas).clamp(0, 64);
            }
        }
        let i = v.instrumento.and_then(|i| self.c.instrumentos.get(i));
        let s = i.and_then(|i| i.sintetico.as_ref().map(|s| (i, s)));
        match v.aguanta {
            Some(0) => {
                if s.is_some() {
                    // El programa dice cómo se apaga, desde la línea que se le ponga.
                    v.de_volumen.va = v.decae as usize;
                    (v.de_volumen.espera, v.aguanta) = (0, None);
                } else {
                    v.volumen = if v.decae == 0 {
                        0
                    } else {
                        (v.volumen - v.decae).max(0)
                    };
                    if v.volumen == 0 {
                        v.aguanta = None;
                    }
                }
            }
            Some(q) if !v.sigue_aguantando => v.aguanta = Some(q - 1),
            _ => {}
        }
        if let Some((i, s)) = s {
            v.seguir_volumen(i, s);
            v.seguir_onda(i, s);
        }
        v.periodo = v.periodo.clamp(28.0, 32_000.0);
    }

    fn avanzar(&mut self) {
        if self.paso == 0 {
            self.leer_fila();
        }
        for n in 0..self.voces.len() {
            self.mover(n);
        }
        self.paso += 1;
        if self.paso < self.pasos {
            return;
        }
        self.paso = 0;
        if self.repite > 1 {
            self.repite -= 1;
            self.salta = None;
            return;
        }
        self.repite = 0;
        let filas = self.bloque().map_or(1, |b| b.filas);
        match self.salta.take() {
            // Una vuelta dentro del mismo bloque.
            Some((usize::MAX, fila)) => self.fila = fila,
            Some((a, fila)) => self.ir(a, fila),
            None if self.fila + 1 < filas => self.fila += 1,
            None => self.ir(self.posicion + 1, 0),
        }
    }

    fn ir(&mut self, posicion: usize, fila: usize) {
        (self.posicion, self.fila, self.vuelta) = (posicion, fila, (0, 0));
        let filas = self.bloque().map_or(1, |b| b.filas);
        self.fila = self.fila.min(filas - 1);
        // Donde ya se ha estado empieza otra vuelta.
        self.acabada |=
            posicion >= self.c.orden.len() || !self.vistas.insert((posicion, self.fila));
    }
}

impl Voz {
    /// La línea siguiente del programa del volumen.
    fn seguir_volumen(&mut self, i: &Instrumento, s: &Sintetico) {
        let p = &mut self.de_volumen;
        if p.cada == 0 {
            return;
        }
        if p.falta > 0 {
            p.falta -= 1;
            return;
        }
        let mut a_la_onda = None;
        if p.espera > 0 {
            p.espera -= 1;
        } else {
            // Un salto a otro salto no se sigue: puede no acabar.
            for _ in 0..2 {
                let que = *s.volumen.get(p.va).unwrap_or(&0xFF);
                let con = *s.volumen.get(p.va + 1).unwrap_or(&0);
                p.va += match que {
                    0xFF | 0xFB => 0,
                    0xF0..=0xFE => 2,
                    _ => 1,
                };
                match que {
                    0xFE => {
                        p.va = con.into();
                        continue;
                    }
                    0xFA => a_la_onda = Some(con),
                    0xF4 | 0xF5 => self.envuelve = Some((con.into(), que == 0xF5)),
                    0xF3 => p.paso = con.into(),
                    0xF2 => p.paso = -i32::from(con),
                    0xF1 => p.espera = con,
                    0xF0 => p.cada = con,
                    0..=0x40 => self.volumen_suyo = que.into(),
                    _ => {}
                }
                break;
            }
        }
        p.falta = p.cada.saturating_sub(1);
        let paso = p.paso;
        if let Some((onda, sigue)) = self.envuelve
            && let Some(g) = i.grabaciones.get(onda).filter(|g| g.datos.len() == 128)
        {
            self.volumen_suyo = ((i32::from(g.datos[self.envuelve_va & 127]) >> 8) + 128) >> 2;
            self.envuelve_va += 1;
            if self.envuelve_va >= 128 {
                self.envuelve_va = 0;
                if !sigue {
                    self.envuelve = None;
                }
            }
        }
        self.volumen_suyo = (self.volumen_suyo + paso).clamp(0, 64);
        if let Some(a) = a_la_onda {
            self.de_onda.va = a.into();
            self.de_onda.espera = 0;
        }
    }

    /// La línea siguiente del programa de la onda y del tono.
    fn seguir_onda(&mut self, i: &Instrumento, s: &Sintetico) {
        let p = &mut self.de_onda;
        let en = |n: usize| *s.onda.get(n).unwrap_or(&0xFF);
        if p.cada > 0 && p.falta > 0 {
            p.falta -= 1;
        } else if p.cada > 0 {
            let mut al_volumen = None;
            if p.espera > 0 {
                p.espera -= 1;
            } else {
                for _ in 0..2 {
                    let (que, con) = (en(p.va), en(p.va + 1));
                    p.va += match que {
                        0xFF | 0xFB => 0,
                        0xFD | 0xF6 => 1,
                        0xF0..=0xFE => 2,
                        _ => 1,
                    };
                    match que {
                        0xFE if con != 0xFF => {
                            p.va = con.into();
                            continue;
                        }
                        0xFE => p.va -= 2,
                        0xFC => {
                            p.va -= 1;
                            (self.arpegio_desde, self.arpegio_va) = (p.va, p.va);
                            while !matches!(en(p.va), 0xFD | 0xFF) {
                                p.va += 1;
                            }
                            p.va += usize::from(en(p.va) == 0xFD);
                        }
                        0xFA => al_volumen = Some(con),
                        0xF6 => self.periodo = self.periodo_base,
                        0xF5 => self.temblor.0 = con.into(),
                        0xF4 => self.temblor.1 = con.into(),
                        0xF3 => p.paso = -i32::from(con),
                        0xF2 => p.paso = con.into(),
                        0xF1 => p.espera = con,
                        0xF0 => p.cada = con,
                        _ if usize::from(que) < i.grabaciones.len() => {
                            let otra = usize::from(que);
                            if otra != self.grabacion {
                                self.grabacion = otra;
                                (self.va, self.suena) = (self.va.max(0.0), true);
                            }
                        }
                        _ => {}
                    }
                    break;
                }
            }
            p.falta = p.cada.saturating_sub(1);
            self.periodo += f64::from(p.paso);
            if let Some(a) = al_volumen {
                (self.de_volumen.va, self.de_volumen.espera) = (a.into(), 0);
            }
        }
        self.tiembla +=
            f64::from((SENO[(self.temblor_fase >> 5) as usize & 31] * self.temblor.1) >> 10);
        self.temblor_fase = (self.temblor_fase + self.temblor.0) & 1023;
        if self.arpegio_desde > 0 && en(self.arpegio_desde) < 0xF0 {
            if en(self.arpegio_va) >= 0xF0 {
                self.arpegio_va = self.arpegio_desde;
            }
            self.arpegio += i32::from(en(self.arpegio_va));
            self.arpegio_va += 1;
        }
    }

    /// Lo siguiente de la grabación, y avanza.
    fn muestra(&mut self, g: &Grabacion, paso: f64) -> f64 {
        let mide = g.datos.len();
        let hasta = g.vuelta.map_or(mide, |v| v.1);
        // Al cambiar de onda puede quedar fuera.
        if self.va >= hasta as f64 && !self.volver(g, hasta) {
            return 0.0;
        }
        let i = self.va as usize;
        let sigue = match g.vuelta {
            Some((desde, hasta)) if i + 1 >= hasta && !g.vaiven => desde,
            _ => (i + 1).min(mide - 1),
        };
        let (a, b) = (f64::from(g.datos[i]), f64::from(g.datos[sigue]));
        let v = a + (b - a) * self.va.fract();
        self.va += if self.atras { -paso } else { paso };
        let principio = g.vuelta.map_or(0, |v| v.0);
        if self.atras && self.va < principio as f64 {
            if g.vuelta.is_some() {
                (self.va, self.atras) = (principio as f64, false);
            } else {
                self.suena = false;
            }
        }
        v
    }

    /// Del final de la grabación a donde se repite. Si no se repite, se calla.
    fn volver(&mut self, g: &Grabacion, hasta: usize) -> bool {
        let Some((desde, _)) = g.vuelta else {
            self.suena = false;
            return false;
        };
        if g.vaiven {
            (self.va, self.atras) = (hasta as f64 - 1.0, true);
        } else {
            let largo = (hasta - desde) as f64;
            self.va = desde as f64 + (self.va - desde as f64) % largo;
        }
        true
    }
}

impl Maquina for Med {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        // Con más canales, cada uno suena menos.
        let reparte = 0.7 / (self.voces.len().clamp(4, 16) as f64 / 2.0);
        for s in sale {
            if self.acabada {
                *s = [0; 2];
                continue;
            }
            if self.faltan <= 0.0 {
                self.avanzar();
                self.faltan += f64::from(RITMO) / self.por_segundo;
            }
            self.faltan -= 1.0;
            let mut suma = [0.0; 2];
            for (n, v) in self.voces.iter_mut().enumerate() {
                let i = v.instrumento.and_then(|i| self.c.instrumentos.get(i));
                let Some(g) = i.and_then(|i| i.grabaciones.get(v.grabacion)) else {
                    continue;
                };
                if !v.suena || g.datos.is_empty() {
                    continue;
                }
                let mut p = v.periodo + v.tiembla;
                if v.arpegio != 0 {
                    p *= 2_f64.powf(-f64::from(v.arpegio) / 12.0);
                }
                let m = v.muestra(g, self.c.reloj / p.max(28.0) / f64::from(RITMO));
                let canal = self
                    .c
                    .volumenes
                    .get(n)
                    .map_or(64, |v| i32::from(*v).min(64));
                let volumen = (v.volumen + v.tiembla_volumen).clamp(0, 64);
                let volumen = volumen * v.volumen_suyo * canal * self.c.volumen;
                let m = m * f64::from(volumen) / f64::from(1 << 24) * reparte;
                suma[0] += m * f64::from(256 - v.lado) / 128.0;
                suma[1] += m * f64::from(v.lado) / 128.0;
            }
            *s = suma.map(|v| v.clamp(-32_768.0, 32_767.0) as i16);
        }
    }

    fn acabada(&self) -> bool {
        self.acabada
    }
}
