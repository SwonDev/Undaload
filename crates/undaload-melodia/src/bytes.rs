//! Leer números y nombres de unos bytes que pueden acabarse antes de tiempo.

use std::io::Read as _;

use crate::{Falla, Res};

pub fn u8_en(b: &[u8], i: usize) -> Res<u8> {
    b.get(i).copied().ok_or(Falla::Danado)
}

pub fn trozo(b: &[u8], i: usize, cuanto: usize) -> Res<&[u8]> {
    b.get(i..i.checked_add(cuanto).ok_or(Falla::Danado)?)
        .ok_or(Falla::Danado)
}

pub fn le16(b: &[u8], i: usize) -> Res<u16> {
    let t = trozo(b, i, 2)?;
    Ok(u16::from_le_bytes([t[0], t[1]]))
}

pub fn be16(b: &[u8], i: usize) -> Res<u16> {
    le16(b, i).map(u16::swap_bytes)
}

pub fn le32(b: &[u8], i: usize) -> Res<u32> {
    let t = trozo(b, i, 4)?;
    Ok(u32::from_le_bytes([t[0], t[1], t[2], t[3]]))
}

pub fn be32(b: &[u8], i: usize) -> Res<u32> {
    le32(b, i).map(u32::swap_bytes)
}

/// Un nombre: acaba en el primer cero, y si no es UTF-8 se lee como Latin-1. Sin nada que no se vea.
pub fn nombre(b: &[u8]) -> String {
    let b = b.split(|c| *c == 0).next().unwrap_or_default();
    let suyo = match std::str::from_utf8(b) {
        Ok(t) => t.to_owned(),
        Err(_) => b.iter().map(|c| char::from(*c)).collect(),
    };
    limpio(&suyo)
}

/// Sin saltos, sin invisibles y sin pasarse de largo.
pub fn limpio(t: &str) -> String {
    let ve = |c: char| {
        !c.is_control()
            && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
    };
    let suyo: String = t
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| ve(*c))
        .take(200)
        .collect();
    let suyo = suyo.trim();
    // Así dicen muchos que no lo saben.
    if matches!(suyo, "<?>" | "?" | "") {
        String::new()
    } else {
        suyo.to_owned()
    }
}

/// Lo que hay dentro de un GZIP, sin pasar de `tope`.
pub fn sin_gzip(b: &[u8], tope: u64) -> Res<Vec<u8>> {
    let mut sale = Vec::new();
    flate2::read::GzDecoder::new(b)
        .take(tope + 1)
        .read_to_end(&mut sale)?;
    if sale.len() as u64 > tope {
        return Err(Falla::Demasiado);
    }
    Ok(sale)
}
