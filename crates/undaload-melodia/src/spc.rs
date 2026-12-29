//! Música de Super Nintendo: una foto de la memoria de su chip de sonido mientras tocaba.

use s_apu::SnesApu;

use crate::bytes::{le16, nombre, trozo};
use crate::{Cartel, Falla, Maquina, Pista, Res};

/// Al que trabaja el chip.
const RITMO: u32 = 32_000;
/// Lo que ocupa sin lo que añadieron después.
const ENTERO: usize = 0x1_0200;

pub fn cartel(b: &[u8]) -> Res<Cartel> {
    if b.len() < ENTERO - 0x80 {
        return Err(Falla::Danado);
    }
    let numero = |t: &[u8]| -> Option<f64> {
        let t = t.split(|c| *c == 0).next()?;
        std::str::from_utf8(t).ok()?.trim().parse().ok()
    };
    // La ficha va escrita con letras o con números, y nada dice cuál.
    let letras = b[0xA9..0xB1]
        .iter()
        .all(|c| *c == 0 || c.is_ascii_digit() || *c == b' ');
    let (segundos, fundido, autor) = if letras {
        (numero(&b[0xA9..0xAC]), numero(&b[0xAC..0xB1]), 0xB1)
    } else {
        let fundido = u32::from_le_bytes([b[0xAC], b[0xAD], b[0xAE], b[0xAF]]);
        (
            Some(f64::from(le16(b, 0xA9)?)),
            Some(f64::from(fundido)),
            0xB0,
        )
    };
    let segundos = segundos.filter(|s| *s > 0.0);
    let mut c = Cartel {
        formato: "Música de Super Nintendo".to_owned(),
        album: nombre(&b[0x4E..0x6E]),
        autor: nombre(&b[autor..autor + 32]),
        pistas: vec![Pista {
            titulo: nombre(&b[0x2E..0x4E]),
            segundos,
            fundido: fundido.filter(|_| segundos.is_some()).map(|f| f / 1000.0),
        }],
        ..Cartel::default()
    };
    if let Some(mas) = b
        .get(ENTERO..)
        .filter(|m| m.starts_with(b"xid6") && m.len() > 8)
    {
        ampliada(&mas[8..], &mut c);
    }
    Ok(c)
}

/// La ficha ampliada: nombres que no cabían y los tiempos exactos.
fn ampliada(b: &[u8], c: &mut Cartel) {
    // En vueltas del reloj de 64 kHz.
    let (mut entrada, mut vuelta, mut veces, mut final_, mut fundido) = (0, 0, 1, 0, None);
    let mut va = 0;
    while let Ok(cabeza) = trozo(b, va, 4) {
        let (cual, aparte, valor) = (cabeza[0], cabeza[1] != 0, le16(cabeza, 2).unwrap_or(0));
        va += 4;
        let datos = if aparte {
            let Ok(t) = trozo(b, va, usize::from(valor)) else {
                break;
            };
            va += usize::from(valor).next_multiple_of(4);
            t
        } else {
            &[]
        };
        let numero = || match datos {
            [a, b, c, d, ..] => u32::from_le_bytes([*a, *b, *c, *d]),
            _ => u32::from(valor),
        };
        match cual {
            0x01 => c.pistas[0].titulo = nombre(datos),
            0x02 => c.album = nombre(datos),
            0x03 => c.autor = nombre(datos),
            0x30 => entrada = numero(),
            0x31 => vuelta = numero(),
            0x32 => final_ = numero(),
            0x33 => fundido = Some(numero()),
            0x35 => veces = u32::from(cabeza[2]).clamp(1, 9),
            _ => {}
        }
    }
    let en = |v: u32| f64::from(v) / 64_000.0;
    let dura = en(entrada) + en(vuelta) * f64::from(veces) + en(final_);
    if dura > 0.0 {
        c.pistas[0].segundos = Some(dura);
        c.pistas[0].fundido = fundido.map(en);
    }
}

struct Snes(Box<SnesApu>);

pub fn maquina(b: &[u8]) -> Res<Box<dyn Maquina>> {
    // A algunos les falta el final, que es una copia de la memoria de arranque y no se oye.
    let mut entero = b[..b.len().min(ENTERO)].to_vec();
    entero.resize(ENTERO, 0);
    let mut suya = Box::new(SnesApu::from_spc_bytes(&entero).map_err(|_| Falla::Danado)?);
    // Lo que quedara del eco de otra canción haría un chasquido al empezar.
    suya.clear_echo_buffer();
    Ok(Box::new(Snes(suya)))
}

impl Maquina for Snes {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        self.0.clock_native_samples(sale);
    }
}
