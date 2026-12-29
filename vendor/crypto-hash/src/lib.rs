//! SHA-1 y SHA-256 con lo que trae macOS (CommonCrypto). Ver `PROCEDENCIA.md`.

#![cfg(target_vendor = "apple")]

use std::ffi::{c_int, c_void};
use std::io::{self, Write};

/// Las sumas que se piden.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Algorithm {
    SHA1,
    SHA256,
}

/// `CC_SHA1_CTX`: 24 números de 32 bits.
type Sha1 = [u32; 24];
/// `CC_SHA256_CTX`: 26.
type Sha256 = [u32; 26];

// SAFETY: son las firmas de `CommonCrypto/CommonDigest.h`, dentro de libSystem.
unsafe extern "C" {
    fn CC_SHA1_Init(c: *mut Sha1) -> c_int;
    fn CC_SHA1_Update(c: *mut Sha1, datos: *const c_void, bytes: u32) -> c_int;
    fn CC_SHA1_Final(suma: *mut u8, c: *mut Sha1) -> c_int;
    fn CC_SHA256_Init(c: *mut Sha256) -> c_int;
    fn CC_SHA256_Update(c: *mut Sha256, datos: *const c_void, bytes: u32) -> c_int;
    fn CC_SHA256_Final(suma: *mut u8, c: *mut Sha256) -> c_int;
}

#[derive(Clone, Debug)]
enum Va {
    Sha1(Sha1),
    Sha256(Sha256),
}

/// Suma lo que se le escribe.
#[derive(Clone, Debug)]
pub struct Hasher(Va);

impl Hasher {
    #[must_use]
    pub fn new(algorithm: Algorithm) -> Self {
        Self(match algorithm {
            Algorithm::SHA1 => {
                let mut c = [0; 24];
                // SAFETY: `c` mide lo que `CC_SHA1_CTX`.
                unsafe { CC_SHA1_Init(&raw mut c) };
                Va::Sha1(c)
            }
            Algorithm::SHA256 => {
                let mut c = [0; 26];
                // SAFETY: `c` mide lo que `CC_SHA256_CTX`.
                unsafe { CC_SHA256_Init(&raw mut c) };
                Va::Sha256(c)
            }
        })
    }

    /// La suma de todo lo escrito. Después, empieza de cero.
    pub fn finish(&mut self) -> Vec<u8> {
        match &mut self.0 {
            Va::Sha1(c) => {
                let mut suma = vec![0; 20];
                // SAFETY: escribe 20 bytes, y `c` se empezó en `new`.
                unsafe {
                    CC_SHA1_Final(suma.as_mut_ptr(), c);
                    CC_SHA1_Init(c);
                }
                suma
            }
            Va::Sha256(c) => {
                let mut suma = vec![0; 32];
                // SAFETY: escribe 32 bytes, y `c` se empezó en `new`.
                unsafe {
                    CC_SHA256_Final(suma.as_mut_ptr(), c);
                    CC_SHA256_Init(c);
                }
                suma
            }
        }
    }
}

impl Write for Hasher {
    fn write(&mut self, datos: &[u8]) -> io::Result<usize> {
        // Cuenta los bytes con 32 bits: lo que pase de ahí, en la siguiente.
        let caben = u32::try_from(datos.len()).unwrap_or(u32::MAX);
        let de = datos.as_ptr().cast();
        // SAFETY: `de` tiene al menos `caben` bytes, y el contexto se empezó en `new`.
        unsafe {
            match &mut self.0 {
                Va::Sha1(c) => CC_SHA1_Update(c, de, caben),
                Va::Sha256(c) => CC_SHA256_Update(c, de, caben),
            }
        };
        Ok(caben as usize)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// La suma de unos datos.
#[must_use]
pub fn digest(algorithm: Algorithm, data: &[u8]) -> Vec<u8> {
    let mut h = Hasher::new(algorithm);
    // Escribir en memoria no falla.
    let _ = h.write_all(data);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(suma: &[u8]) -> String {
        suma.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Los ejemplos de FIPS 180-4.
    #[test]
    fn suma_lo_mismo_que_la_norma() {
        for (cual, texto, suma) in [
            (
                Algorithm::SHA1,
                "",
                "da39a3ee5e6b4b0d3255bfef95601890afd80709",
            ),
            (
                Algorithm::SHA1,
                "abc",
                "a9993e364706816aba3e25717850c26c9cd0d89d",
            ),
            (
                Algorithm::SHA256,
                "",
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            ),
            (
                Algorithm::SHA256,
                "abc",
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ),
        ] {
            assert_eq!(
                hex(&digest(cual, texto.as_bytes())),
                suma,
                "{cual:?} {texto}"
            );
        }
    }

    #[test]
    fn a_trozos_sale_lo_mismo_y_despues_empieza_de_cero() {
        let datos: Vec<u8> = (0..200_000_u32).map(|n| (n % 251) as u8).collect();
        for cual in [Algorithm::SHA1, Algorithm::SHA256] {
            let mut h = Hasher::new(cual);
            for trozo in datos.chunks(997) {
                h.write_all(trozo).unwrap();
            }
            assert_eq!(h.finish(), digest(cual, &datos));
            assert_eq!(h.finish(), digest(cual, b""));
        }
    }
}
