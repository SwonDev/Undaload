//! PolyTracker, de PC. La lectura sigue a `libxmp` (MIT).

use crate::bytes::{le16, le32, nombre, trozo, u8_en};
use crate::modulo::{Casilla, Muestra, Raro, nota, volumen};
use crate::{Falla, Res};

const FILAS: usize = 64;
const CABECERA: usize = 608;
/// El volumen no sube por igual: así suena cada nivel.
const VOLUMENES: [u8; 65] = [
    0, 5, 8, 10, 12, 14, 15, 17, 18, 20, 21, 22, 23, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35,
    36, 37, 37, 38, 39, 40, 41, 42, 42, 43, 44, 45, 46, 46, 47, 48, 49, 49, 50, 51, 51, 52, 53, 54,
    54, 55, 56, 56, 57, 58, 58, 59, 59, 60, 61, 61, 62, 63, 63, 64, 64,
];

pub fn lo_es(cabeza: &[u8]) -> bool {
    cabeza.get(44..48) == Some(b"PTMF")
}

fn nivel(v: u8) -> u8 {
    VOLUMENES[usize::from(v.min(64))]
}

pub fn leer(b: &[u8]) -> Res<Raro> {
    let [ordenes, instrumentos, patrones, canales] =
        [32, 34, 36, 38].map(|i| le16(b, i).map_or(0, usize::from));
    if ordenes > 256 || instrumentos > 128 || patrones > 128 || !(1..=32).contains(&canales) {
        return Err(Falla::Danado);
    }
    let mut r = Raro {
        nombre: nombre(trozo(b, 0, 28)?),
        canales,
        // El 254 se salta y el 255 es el final.
        ordenes: trozo(b, 96, ordenes)?
            .iter()
            .take_while(|o| **o != 255)
            .copied()
            .filter(|o| usize::from(*o) < patrones)
            .collect(),
        pasos: 6,
        pulso: 125,
        lados: trozo(b, 64, canales)?
            .iter()
            .map(|p| (p & 15) * 17)
            .collect(),
        ..Raro::default()
    };
    for p in 0..patrones {
        let donde = usize::from(le16(b, 352 + p * 2)?) * 16;
        r.patrones.push(patron(b, donde, canales)?);
    }
    for i in 0..instrumentos {
        r.muestras
            .push(muestra(b, trozo(b, CABECERA + i * 80, 80)?)?);
    }
    if r.patrones.is_empty() || r.ordenes.is_empty() {
        return Err(Falla::Danado);
    }
    r.repartir();
    Ok(r)
}

fn muestra(b: &[u8], f: &[u8]) -> Res<Muestra> {
    let tipo = f[0];
    let bits16 = tipo & 16 != 0;
    let ancho = 1 + usize::from(bits16);
    let [donde, mide, desde, hasta] =
        [18, 22, 26, 30].map(|i| le32(f, i).map_or(0, |v| v as usize));
    let suya = if tipo & 3 == 1 {
        let desde = donde.min(b.len());
        &b[desde..donde.saturating_add(mide).min(b.len()).max(desde)]
    } else {
        &[]
    };
    // Cada byte es lo que cambia desde el anterior, también en las de 16 bits.
    let mut antes = 0_u8;
    let bytes: Vec<u8> = suya
        .iter()
        .map(|v| {
            antes = antes.wrapping_add(*v);
            antes
        })
        .collect();
    let datos: Vec<i16> = if bits16 {
        let t = bytes.as_chunks::<2>().0;
        t.iter().map(|x| i16::from_le_bytes(*x)).collect()
    } else {
        bytes.iter().map(|v| i16::from(*v as i8)).collect()
    };
    let (desde, hasta) = (desde / ancho, (hasta / ancho).min(datos.len()));
    Ok(Muestra {
        nombre: nombre(&f[48..76]),
        vuelta: (tipo & 12 != 0 && hasta > desde + 2).then(|| (desde, hasta - desde)),
        vaiven: tipo & 8 != 0,
        datos,
        bits16,
        volumen: nivel(f[13]),
        ritmo: f64::from(le16(f, 14)?),
        ..Muestra::default()
    })
}

fn patron(b: &[u8], donde: usize, canales: usize) -> Res<Vec<Casilla>> {
    let mut suyo = vec![Casilla::default(); FILAS * canales];
    let (mut va, mut fila) = (donde, 0);
    let mut sigue = || {
        va += 1;
        u8_en(b, va - 1)
    };
    while donde != 0 && fila < FILAS {
        let x = sigue()?;
        if x == 0 {
            fila += 1;
            continue;
        }
        let mut c = Casilla::default();
        if x & 0x20 != 0 {
            c.nota = match sigue()? {
                255 => 0,
                254 => 97,
                n => nota(n),
            };
            c.instrumento = sigue()?;
        }
        if x & 0x40 != 0 {
            (c.efecto, c.cuanto) = efecto(sigue()?, sigue()?);
        }
        if x & 0x80 != 0 {
            c.volumen = volumen(nivel(sigue()?));
        }
        let canal = usize::from(x & 0x1F);
        if canal < canales {
            suyo[fila * canales + canal] = c;
        }
    }
    Ok(suyo)
}

/// Como lo dice un XM. Lo que no sabe decir se deja.
fn efecto(que: u8, con: u8) -> (u8, u8) {
    match que {
        0x0C => (que, nivel(con)),
        // La fila a la que se salta va en hexadecimal.
        0x0D => (que, ((con.min(63) / 10) << 4) | (con.min(63) % 10)),
        0x0E if con >> 4 == 8 => (8, (con & 15) * 17),
        0x11 => (0x1B, con),
        // Un temblor cuatro veces más corto.
        0x12 => (4, con & 0xF0 | (con & 15).div_ceil(4)),
        0..=0x10 => (que, con),
        _ => (0, 0),
    }
}
