//! Infohash BitTorrent de 20 bytes con parseo hex y base32.

use std::fmt;

/// Infohash de un torrent: el v1 (SHA-1) o, si es solo v2, los primeros 20 bytes del suyo (SHA-256),
/// que es como lo identifican la red y los demás programas.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub struct InfoHash([u8; 20]);

impl InfoHash {
    /// Hash de 20 bytes ceros (con el que algunas fuentes dicen «sin resultados»).
    pub const ZERO: Self = Self([0; 20]);

    /// Bytes crudos.
    pub fn as_bytes(&self) -> &[u8; 20] {
        &self.0
    }

    /// Hash de 20 bytes ceros.
    pub fn is_zero(&self) -> bool {
        self.0 == [0; 20]
    }

    /// Parsea hexadecimal (40 caracteres, o los 64 de un v2) o base32 (32 caracteres RFC 4648).
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.len() == 40 {
            Self::from_hex(text)
        } else if text.len() == 32 {
            Self::from_base32(text)
        } else if text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit()) {
            Self::from_hex(&text[..40])
        } else {
            None
        }
    }

    /// Parsea hexadecimal de 40 caracteres (indistinto mayúsculas).
    pub fn from_hex(text: &str) -> Option<Self> {
        if text.len() != 40 {
            return None;
        }
        let mut bytes = [0u8; 20];
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Self(bytes))
    }

    /// Parsea base32 (RFC 4648) de 32 caracteres a 20 bytes.
    pub fn from_base32(text: &str) -> Option<Self> {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
        if text.len() != 32 {
            return None;
        }
        // 32 caracteres base32 → 160 bits = 20 bytes exactos (32·5 = 20·8), sin bits sobrantes.
        let mut bytes = [0u8; 20];
        let mut acc = 0u32;
        let mut bits = 0u32;
        let mut pos = 0usize;
        for ch in text.bytes() {
            let idx = {
                let idx = ALPHABET
                    .iter()
                    .position(|&c| c == ch.to_ascii_uppercase())?;
                idx as u32
            };
            acc = (acc << 5) | idx;
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                bytes[pos] = (acc >> bits) as u8;
                pos += 1;
            }
        }
        if pos != 20 {
            return None;
        }
        Some(Self(bytes))
    }

    /// Hexadecimal en minúsculas (forma canónica de display y dedupe).
    pub fn to_hex(&self) -> String {
        const CIFRAS: &[u8; 16] = b"0123456789abcdef";
        // Sin `format!`: con miles de resultados se pide varias veces por cada uno.
        self.0
            .iter()
            .flat_map(|b| [b >> 4, b & 15])
            .map(|cifra| char::from(CIFRAS[usize::from(cifra)]))
            .collect()
    }
}

impl fmt::Display for InfoHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl fmt::Debug for InfoHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "InfoHash({:?})", self.to_hex())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_invalido() {
        assert!(InfoHash::from_hex("zz6b6858d61da9543d4231a71db4b1c9264b06").is_none());
        assert!(InfoHash::from_hex("2c6b6858d61da9543d4231a71db4b1c9264b068").is_none());
    }

    #[test]
    fn parse_ambos_formatos() {
        assert!(InfoHash::parse("536a1a49b03b7c2cd3310bcf9dc1307ac8e32c8c").is_some());
        assert!(InfoHash::parse("7MQKREFLWT6YWI7ZNTB434YSGIXXTORD").is_some());
        assert!(InfoHash::parse("corta").is_none());
        let v2 = "ab".repeat(20) + &"cd".repeat(12);
        assert_eq!(InfoHash::parse(&v2), InfoHash::from_hex(&"ab".repeat(20)));
        assert!(InfoHash::parse(&v2.replace('c', "z")).is_none());
    }

    #[test]
    fn zero_es_marcador() {
        assert!(InfoHash::ZERO.is_zero());
        assert!(
            !InfoHash::from_hex("536a1a49b03b7c2cd3310bcf9dc1307ac8e32c8c")
                .unwrap()
                .is_zero()
        );
    }
}
