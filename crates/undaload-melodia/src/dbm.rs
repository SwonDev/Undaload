//! DigiBooster Pro, del Amiga: por trozos con su nombre, con envolventes y hasta dos efectos por casilla. La lectura
//! sigue a `libxmp` (MIT).

use crate::bytes::{be16, be32, nombre, trozo, u8_en};
use crate::modulo::{Casilla, Envolvente, Muestra, Raro, nota, poner_en_fila, volumen};
use crate::{Falla, Res};

const MAX_MUESTRAS: usize = 96 << 20;

pub fn lo_es(cabeza: &[u8]) -> bool {
    cabeza.starts_with(b"DBM0")
}

#[derive(Default)]
struct Grabacion {
    datos: Vec<i16>,
    bits16: bool,
}

pub fn leer(b: &[u8]) -> Res<Raro> {
    let version = u8_en(b, 4)?;
    let mut r = Raro {
        pasos: 6,
        pulso: 125,
        ..Raro::default()
    };
    let (mut fichas, mut grabaciones): (&[u8], Vec<Grabacion>) = (&[], Vec::new());
    let (mut instrumentos, mut patrones, mut orden) = (0, 0, Vec::new());
    let mut envolventes: [&[u8]; 2] = [&[]; 2];
    let mut va = 8;
    // Los trozos de cada patrón, porque los muy largos no caben enteros.
    let mut tramos: Vec<std::ops::Range<usize>> = Vec::new();
    while let (Ok(marca), Ok(mide)) = (trozo(b, va, 4), be32(b, va + 4)) {
        let fin = (va + 8).saturating_add(mide as usize);
        let t = &b[va + 8..fin.min(b.len())];
        va = fin;
        match marca {
            b"NAME" => r.nombre = nombre(t),
            b"INFO" => {
                instrumentos = usize::from(be16(t, 0)?).min(128);
                grabaciones.resize_with(be16(t, 2)?.into(), Grabacion::default);
                patrones = usize::from(be16(t, 6)?);
                r.canales = be16(t, 8)?.into();
            }
            b"SONG" if orden.is_empty() => {
                for i in 0..usize::from(be16(t, 44)?).min(256) {
                    orden.push(usize::from(be16(t, 46 + i * 2)?));
                }
            }
            b"INST" => fichas = t,
            b"PATT" if (1..=64).contains(&r.canales) => {
                let mut va = 0;
                for _ in 0..patrones {
                    let filas = usize::from(be16(t, va)?);
                    let mide = be32(t, va + 2)? as usize;
                    let suyo = patron(trozo(t, va + 6, mide)?, filas.clamp(1, 1024), r.canales);
                    va += 6 + mide;
                    let desde = r.patrones.len();
                    r.patrones
                        .extend(suyo.chunks(256 * r.canales).map(<[Casilla]>::to_vec));
                    tramos.push(desde..r.patrones.len());
                }
            }
            b"SMPL" => {
                let (mut va, mut queda) = (0, MAX_MUESTRAS);
                for g in &mut grabaciones {
                    let (marcas, n) = (be32(t, va)?, be32(t, va + 4)? as usize);
                    va += 8;
                    let ancho = match marcas {
                        m if m & 1 != 0 => 1,
                        m if m & 2 != 0 => 2,
                        // De 32 bits no los tocaba ni el suyo.
                        _ => 4,
                    };
                    let suya = trozo(t, va, n.saturating_mul(ancho))?;
                    va += suya.len();
                    queda = queda.checked_sub(n).ok_or(Falla::Demasiado)?;
                    g.bits16 = ancho == 2;
                    g.datos = match ancho {
                        1 => suya.iter().map(|v| i16::from(*v as i8)).collect(),
                        2 => {
                            let t = suya.as_chunks::<2>().0;
                            t.iter().map(|x| i16::from_be_bytes(*x)).collect()
                        }
                        _ => Vec::new(),
                    };
                }
            }
            b"VENV" => envolventes[0] = t,
            b"PENV" => envolventes[1] = t,
            _ => {}
        }
    }
    if r.patrones.is_empty() || orden.is_empty() {
        return Err(Falla::Danado);
    }
    for o in orden {
        for p in tramos.get(o).cloned().unwrap_or_default() {
            r.ordenes
                .push(u8::try_from(p).map_err(|_| Falla::Demasiado)?);
        }
    }
    let mut queda = MAX_MUESTRAS;
    for n in 0..instrumentos {
        let f = trozo(fichas, n * 50, 50)?;
        let cual = usize::from(be16(f, 30)?);
        let g = cual.checked_sub(1).and_then(|c| grabaciones.get(c));
        let (datos, bits16) = g.map_or_else(Default::default, |g| (g.datos.clone(), g.bits16));
        queda = queda.checked_sub(datos.len()).ok_or(Falla::Demasiado)?;
        let (desde, cuanto) = (be32(f, 38)? as usize, be32(f, 42)? as usize);
        let marcas = be16(f, 48)?;
        let cabe = cuanto.min(datos.len().saturating_sub(desde));
        r.muestras.push(Muestra {
            nombre: nombre(&f[..30]),
            vuelta: (marcas & 3 != 0 && cabe > 2).then_some((desde, cabe)),
            vaiven: marcas & 2 != 0,
            datos,
            bits16,
            volumen: be16(f, 32)?.min(64) as u8,
            lado: Some((0x80 + i32::from(be16(f, 46)? as i16)).clamp(0, 255) as u8),
            ritmo: f64::from(be32(f, 34)?),
            ..Muestra::default()
        });
    }
    for (cual, t) in envolventes.into_iter().enumerate() {
        for n in 0..usize::from(be16(t, 0).unwrap_or(0)) {
            let e = trozo(t, 2 + n * 136, 136)?;
            let de = usize::from(be16(e, 0)?);
            let Some(m) = de.checked_sub(1).and_then(|i| r.muestras.get_mut(i)) else {
                continue;
            };
            if e[2] & 1 != 0 {
                m.envolventes[cual] = envolvente(e, cual == 1 && version >= 3)?;
            }
        }
    }
    Ok(r)
}

fn envolvente(e: &[u8], de_lado_nuevo: bool) -> Res<Envolvente> {
    let puntos = (0..=usize::from(e[3]).min(31))
        .map(|i| {
            let cuanto = i32::from(be16(e, 10 + i * 4)? as i16);
            // Los nuevos van de -128 a 128.
            let cuanto = if de_lado_nuevo {
                cuanto / 4 + 32
            } else {
                cuanto
            };
            Ok((be16(e, 8 + i * 4)?, cuanto.clamp(0, 64) as u16))
        })
        .collect::<Res<_>>()?;
    Ok(Envolvente {
        puntos,
        espera: (e[2] & 2 != 0).then_some(e[4]),
        vuelta: (e[2] & 4 != 0).then_some((e[5], e[6])),
    })
}

fn patron(b: &[u8], filas: usize, canales: usize) -> Vec<Casilla> {
    let mut suyo = vec![Casilla::default(); filas * canales];
    let mut b = b.iter().copied();
    let mut fila = 0;
    // Los efectos que no caben en su casilla y valen igual en otro canal: el tempo, los saltos y el volumen de todos.
    let mut sueltos = Vec::new();
    while let Some(c) = b.next() {
        let Some(canal) = usize::from(c).checked_sub(1) else {
            fila += 1;
            continue;
        };
        let lleva = b.next().unwrap_or(0);
        let mut x = [0_u8; 6];
        for (i, v) in x.iter_mut().enumerate() {
            if lleva >> i & 1 != 0 {
                *v = b.next().unwrap_or(0);
            }
        }
        if fila >= filas || canal >= canales {
            continue;
        }
        let mut c = Casilla {
            nota: match x[0] {
                0 => 0,
                0x1F => 97,
                n => nota((n >> 4) * 12 + (n & 15) + 1),
            },
            instrumento: x[1],
            ..Casilla::default()
        };
        for (que, con) in [(x[2], x[3]), (x[4], x[5])] {
            let (que, con) = efecto(que, con);
            // Un XM solo tiene sitio para un efecto y un volumen.
            if que == 0x0C {
                c.volumen = volumen(con);
            } else if que == 8 && c.volumen == 0 && c.efecto | c.cuanto != 0 {
                c.volumen = 0xC0 | con >> 4;
            } else if (que, con) != (0, 0) && (c.efecto, c.cuanto) == (0, 0) {
                (c.efecto, c.cuanto) = (que, con);
            } else if matches!(que, 0x0B | 0x0D | 0x0F | 0x10) {
                sueltos.push((fila, que, con));
            }
        }
        suyo[fila * canales + canal] = c;
    }
    for (fila, que, con) in sueltos {
        poner_en_fila(&mut suyo[fila * canales..(fila + 1) * canales], que, con);
    }
    suyo
}

/// Como lo dice un XM. Lo que no sabe decir se deja.
fn efecto(que: u8, con: u8) -> (u8, u8) {
    let (alto, bajo) = (con >> 4, con & 15);
    match que {
        1 | 2 if alto == 15 => (0x0E, que << 4 | bajo),
        0x0A if alto == 15 && bajo != 0 => (0x0E, 0xB0 | bajo),
        0x0A if bajo == 15 && alto != 0 => (0x0E, 0xA0 | alto),
        0x0E => match alto {
            4 => (0x0E, 0xC0),
            8 => (8, bajo * 17),
            0 | 3 | 5 | 7 => (0, 0),
            _ => (que, con),
        },
        // El tempo de verdad: por debajo de 32 un XM entendería otra cosa.
        0x1C => (0x0F, con.max(32)),
        0x18 | 0x1A.. => (0, 0),
        _ => (que, con),
    }
}
