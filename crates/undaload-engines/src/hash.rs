//! SHA-256 de archivos y de buffers en memoria: el paso «hash primero» del gate.
//!
//! El hash se calcula en streaming (lecturas de 64 KiB) para que archivos grandes (pesos de
//! modelo, medios) no carguen en memoria. La caché de veredictos del
//! [`gate`](crate::gate) se clavea por este SHA-256.

use std::{fs::File, io::Read, path::Path};

use md5::Md5;
use sha2::{Digest, Sha256, Sha512};

use crate::Result;

/// Tamaño de lectura del streaming (64 KiB).
const CHUNK: usize = 64 * 1024;

/// SHA-256 (hex minúsculas) del contenido de `ruta`.
pub fn sha256_archivo(ruta: &Path) -> Result<String> {
    let mut digest = Sha256::new();
    leer(File::open(ruta)?, &mut digest)?;
    Ok(hexadecimal(&digest.finalize()))
}

/// La huella de los primeros `bytes` de `ruta` y la de todo él, en una sola lectura.
pub(crate) fn del_principio_y_entero(ruta: &Path, bytes: u64) -> Result<(String, String)> {
    let mut archivo = File::open(ruta)?;
    let mut digest = Sha256::new();
    leer((&mut archivo).take(bytes), &mut digest)?;
    let principio = hexadecimal(&digest.clone().finalize());
    leer(archivo, &mut digest)?;
    Ok((principio, hexadecimal(&digest.finalize())))
}

/// La huella de los primeros `bytes` de `ruta`.
pub(crate) fn del_principio(ruta: &Path, bytes: u64) -> Result<String> {
    let mut digest = Sha256::new();
    leer(File::open(ruta)?.take(bytes), &mut digest)?;
    Ok(hexadecimal(&digest.finalize()))
}

fn leer(mut de: impl Read, digest: &mut Sha256) -> std::io::Result<()> {
    let mut buffer = [0u8; CHUNK];
    loop {
        match de.read(&mut buffer)? {
            0 => return Ok(()),
            leidos => digest.update(&buffer[..leidos]),
        }
    }
}

/// La huella del archivo en el mismo algoritmo que `publicada`, que se conoce por su largo: 32
/// cifras para MD5, 40 para SHA-1, 128 para SHA-512 y, si no, SHA-256.
///
/// # Errors
/// Si no se puede leer.
pub fn huella_archivo(ruta: &Path, publicada: &str) -> Result<String> {
    match publicada.len() {
        32 => resumen_de::<Md5>(ruta),
        40 => resumen_de::<sha1::Sha1>(ruta),
        128 => resumen_de::<Sha512>(ruta),
        _ => sha256_archivo(ruta),
    }
}

fn resumen_de<D: Digest>(ruta: &Path) -> Result<String> {
    let mut archivo = File::open(ruta)?;
    let mut digest = D::new();
    let mut buffer = [0u8; CHUNK];
    loop {
        let leidos = archivo.read(&mut buffer)?;
        if leidos == 0 {
            break;
        }
        digest.update(&buffer[..leidos]);
    }
    Ok(hexadecimal(&digest.finalize()))
}

/// SHA-256 (hex minúsculas) de un buffer en memoria.
#[must_use]
pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut digest = Sha256::new();
    digest.update(bytes);
    hexadecimal(&digest.finalize())
}

/// Codifica `bytes` en hexadecimal en minúsculas.
#[must_use]
pub fn hexadecimal(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_bytes_vector_conocido() {
        // Vectores FIPS 180-4 (SHA-256 de «abc» y del vacío).
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn sha256_archivo_streaming_igual_a_buffer() {
        let ruta = std::env::temp_dir().join(format!(
            "undaload-engines-hash-stream-{}",
            std::process::id()
        ));
        // > CHUNK para ejercitar el streaming en varias lecturas.
        let contenido = vec![0xabu8; CHUNK * 2 + 100];
        std::fs::write(&ruta, &contenido).expect("write");
        assert_eq!(
            sha256_archivo(&ruta).expect("sha256_archivo"),
            sha256_bytes(&contenido)
        );
        std::fs::remove_file(&ruta).expect("teardown");
    }

    /// El algoritmo sale del largo de la publicada. Con otro, un archivo cambiado pasaría por bueno o el bueno por cambiado.
    #[test]
    fn cada_huella_con_su_algoritmo() {
        let ruta = std::env::temp_dir().join(format!("undaload-huella-{}", std::process::id()));
        std::fs::write(&ruta, b"abc").expect("write");
        for buena in [
            "900150983cd24fb0d6963f7d28e17f72",
            "a9993e364706816aba3e25717850c26c9cd0d89d",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
             2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
        ] {
            assert_eq!(huella_archivo(&ruta, buena).expect("leer"), buena);
        }
        // De un largo que no es de ninguno, no coincide.
        assert_ne!(huella_archivo(&ruta, "abc").expect("leer"), "abc");
        std::fs::remove_file(&ruta).expect("quitar");
        assert!(huella_archivo(&ruta, "").is_err());
    }
}
