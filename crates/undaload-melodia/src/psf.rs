//! El envoltorio de la música de muchas consolas (PSF): el programa que la tocaba, comprimido, y sus etiquetas. Casi
//! siempre lleva aparte, en otro archivo, lo que comparten todas las canciones del juego.

use std::collections::HashMap;
use std::io::Read as _;

use crate::bytes::{le32, limpio, trozo};
use crate::{Cartel, Falla, Maquina, Pista, Res, ds, gba, ncsf, psx, ssf};

/// Un archivo puede pedir otro, y ese, otro.
const MAX_HONDO: usize = 10;
const MAX_CAPAS: usize = 32;

#[derive(Clone, Copy, PartialEq)]
enum Consola {
    PlayStation,
    PlayStation2,
    Saturn,
    Dreamcast,
    Nintendo64,
    GameBoyAdvance,
    SuperNintendo,
    NintendoDs,
    /// La misma consola, sin el programa: solo sus canciones y sus sonidos.
    NitroDs,
    Capcom,
}
use Consola::{
    Capcom, Dreamcast, GameBoyAdvance, Nintendo64, NintendoDs, NitroDs, PlayStation, PlayStation2,
    Saturn, SuperNintendo,
};

impl Consola {
    fn de(version: u8) -> Option<Self> {
        Some(match version {
            0x01 => PlayStation,
            0x02 => PlayStation2,
            0x11 => Saturn,
            0x12 => Dreamcast,
            0x21 => Nintendo64,
            0x22 => GameBoyAdvance,
            0x23 => SuperNintendo,
            0x24 => NintendoDs,
            0x25 => NitroDs,
            0x41 => Capcom,
            _ => return None,
        })
    }

    fn nombre(self) -> &'static str {
        match self {
            PlayStation => "PlayStation",
            PlayStation2 => "PlayStation 2",
            Saturn => "Sega Saturn",
            Dreamcast => "Dreamcast",
            Nintendo64 => "Nintendo 64",
            GameBoyAdvance => "Game Boy Advance",
            SuperNintendo => "Super Nintendo",
            NintendoDs | NitroDs => "Nintendo DS",
            Capcom => "una recreativa de Capcom",
        }
    }

    /// Lo que puede ocupar un programa ya sin comprimir.
    fn tope(self) -> u64 {
        match self {
            PlayStation => (2 << 20) + 0x800,
            Saturn => (512 << 10) + 4,
            NintendoDs => (256 << 20) + 8,
            _ => (32 << 20) + 12,
        }
    }

    fn se_toca(self) -> bool {
        matches!(
            self,
            PlayStation | Saturn | GameBoyAdvance | NintendoDs | NitroDs
        )
    }
}

pub fn lo_es(cabeza: &[u8]) -> bool {
    cabeza.starts_with(b"PSF") && cabeza.get(3).is_some_and(|v| Consola::de(*v).is_some())
}

/// ¿Es de los que se saben tocar?
pub fn se_toca(cabeza: &[u8]) -> bool {
    let c = cabeza.get(3).and_then(|v| Consola::de(*v));
    c.is_some_and(Consola::se_toca)
}

/// Un archivo por partes, sin abrir nada.
struct Sobre<'a> {
    consola: Consola,
    /// Lo que va delante del programa: cada consola pone ahí lo que quiere.
    reserva: &'a [u8],
    /// El programa, comprimido.
    programa: &'a [u8],
    etiquetas: HashMap<String, String>,
}

fn sobre(b: &[u8]) -> Res<Sobre<'_>> {
    if !b.starts_with(b"PSF") {
        return Err(Falla::Danado);
    }
    let consola = b
        .get(3)
        .and_then(|v| Consola::de(*v))
        .ok_or(Falla::Danado)?;
    let reserva = trozo(b, 16, le32(b, 4)? as usize)?;
    let desde = 16 + reserva.len();
    let programa = trozo(b, desde, le32(b, 8)? as usize)?;
    let mut e = HashMap::new();
    if let Some(t) = b
        .get(desde + programa.len()..)
        .and_then(|t| t.strip_prefix(b"[TAG]"))
    {
        for l in t[..t.len().min(50_000)].split(|c| *c == b'\n') {
            let l: String = match std::str::from_utf8(l) {
                Ok(l) => l.to_owned(),
                Err(_) => l.iter().map(|c| char::from(*c)).collect(),
            };
            if let Some((clave, valor)) = l.split_once('=') {
                e.entry(clave.trim().to_lowercase())
                    .or_insert_with(|| valor.trim().to_owned());
            }
        }
    }
    Ok(Sobre {
        consola,
        reserva,
        programa,
        etiquetas: e,
    })
}

/// «2:03.500», o solo los segundos.
fn tiempo(t: &str) -> Option<f64> {
    t.split(':').try_fold(0.0, |s, p| {
        let p: f64 = p.trim().replace(',', ".").parse().ok()?;
        Some(s * 60.0 + p)
    })
}

pub fn cartel(b: &[u8]) -> Res<Cartel> {
    let s = sobre(b)?;
    let e = &s.etiquetas;
    let de = |cual: &str| e.get(cual).map(|t| limpio(t)).unwrap_or_default();
    let segundos = e.get("length").and_then(|t| tiempo(t));
    Ok(Cartel {
        formato: format!("Música de {}", s.consola.nombre()),
        album: de("game"),
        autor: de("artist"),
        derechos: de("copyright"),
        aparte: de("_lib"),
        pistas: vec![Pista {
            titulo: de("title"),
            segundos,
            fundido: e
                .get("fade")
                .and_then(|t| tiempo(t))
                .filter(|_| segundos.is_some()),
        }],
        ..Cartel::default()
    })
}

/// Los archivos de al lado, con su nombre.
pub type Vecinos<'a> = &'a [(&'a str, &'a [u8])];

/// Lo que va debajo, lo suyo y lo que va encima, en el orden en que se pone.
fn capas<'a>(
    b: &'a [u8],
    vecinos: Vecinos<'a>,
    hondo: usize,
    sale: &mut Vec<Sobre<'a>>,
) -> Res<()> {
    if hondo > MAX_HONDO || sale.len() >= MAX_CAPAS {
        return Err(Falla::Danado);
    }
    let s = sobre(b)?;
    let consola = s.consola;
    let busca = |pide: &str| {
        // Con los sonidos de otro juego sonaría otra cosa, o nada.
        let v = vecinos.iter().find(|v| v.0.eq_ignore_ascii_case(pide));
        v.map(|v| v.1).ok_or(Falla::FaltaVecino)
    };
    let encima: Vec<String> = (2..MAX_CAPAS)
        .map_while(|n| s.etiquetas.get(&format!("_lib{n}")).cloned())
        .collect();
    if let Some(pide) = s.etiquetas.get("_lib") {
        capas(busca(pide)?, vecinos, hondo + 1, sale)?;
    }
    sale.push(s);
    for pide in encima {
        capas(busca(&pide)?, vecinos, hondo + 1, sale)?;
    }
    if sale.iter().any(|s| s.consola != consola) {
        return Err(Falla::Danado);
    }
    Ok(())
}

pub fn maquina(b: &[u8], vecinos: Vecinos<'_>) -> Res<Box<dyn Maquina>> {
    if !se_toca(b) {
        return Err(Falla::SinChip);
    }
    let mut suyas = Vec::new();
    capas(b, vecinos, 0, &mut suyas)?;
    let consola = suyas[0].consola;
    // Las hay que solo dicen qué canción es.
    let programas = suyas
        .iter()
        .filter(|s| !s.programa.is_empty())
        .map(|s| soltar(s.programa, consola.tope()))
        .collect::<Res<Vec<_>>>()?;
    let etiqueta = |cual: &str| suyas.iter().rev().find_map(|s| s.etiquetas.get(cual));
    match consola {
        Saturn => ssf::maquina(&programas),
        GameBoyAdvance => gba::maquina(&programas),
        NintendoDs => ds::maquina(&programas),
        NitroDs => {
            let cual = suyas.iter().rev().find_map(|s| le32(s.reserva, 0).ok());
            let suyo = programas.into_iter().next_back().ok_or(Falla::Danado)?;
            ncsf::maquina(suyo, cual.unwrap_or(0))
        }
        PlayStation => psx::maquina(
            &programas,
            etiqueta("_refresh").and_then(|r| r.parse().ok()),
        ),
        _ => Err(Falla::SinChip),
    }
}

fn soltar(b: &[u8], tope: u64) -> Res<Vec<u8>> {
    let mut sale = Vec::new();
    flate2::read::ZlibDecoder::new(b)
        .take(tope)
        .read_to_end(&mut sale)?;
    Ok(sale)
}
