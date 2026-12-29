//! Lo que dice la cabecera de un ejecutable de Windows, sin abrirlo.

use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;

/// Para qué procesador es.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Procesador {
    X64,
    X86,
    Arm64,
    Otro,
}

/// Qué clase de programa es.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clase {
    /// Con ventanas.
    Ventanas,
    /// De consola.
    Consola,
    /// Un controlador: va dentro del núcleo de Windows.
    Controlador,
    Otra,
}

/// Lo leído de una cabecera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cabecera {
    pub procesador: Procesador,
    pub clase: Clase,
    pub biblioteca: bool,
}

/// Qué es un archivo que empieza como los programas de Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ejecutable {
    Pe(Cabecera),
    /// De Windows de 16 bits o de DOS: ya no lo abre ni Windows.
    DeAntes,
}

/// Lee la cabecera. Nada si no es un programa.
#[must_use]
pub fn leer(ruta: &Path) -> Option<Ejecutable> {
    let mut archivo = File::open(ruta).ok()?;
    let mut dos = [0; 64];
    archivo.read_exact(&mut dos).ok()?;
    if &dos[..2] != b"MZ" {
        return None;
    }
    let donde = u32::from_le_bytes(dos[60..64].try_into().ok()?);
    let mut nt = [0; 96];
    let entera = archivo
        .seek(SeekFrom::Start(donde.into()))
        .and_then(|_| archivo.read_exact(&mut nt))
        .is_ok();
    if !entera || &nt[..4] != b"PE\0\0" {
        return Some(Ejecutable::DeAntes);
    }
    let dos_bytes = |i: usize| u16::from_le_bytes([nt[i], nt[i + 1]]);
    Some(Ejecutable::Pe(Cabecera {
        procesador: match dos_bytes(4) {
            0x8664 => Procesador::X64,
            0x014c => Procesador::X86,
            0xaa64 => Procesador::Arm64,
            _ => Procesador::Otro,
        },
        // Tras la firma y la cabecera COFF, de 24 bytes, a 68 de la opcional: igual en 32 y en 64 bits.
        clase: match dos_bytes(24 + 68) {
            1 => Clase::Controlador,
            2 => Clase::Ventanas,
            3 => Clase::Consola,
            _ => Clase::Otra,
        },
        biblioteca: dos_bytes(22) & 0x2000 != 0,
    }))
}

/// Un ejecutable mínimo, para las pruebas: con cabecera y nada que ejecutar.
#[cfg(test)]
pub(super) fn de_mentira(maquina: u16, subsistema: u16) -> Vec<u8> {
    let mut b = vec![0; 512];
    b[..2].copy_from_slice(b"MZ");
    b[60] = 0x80;
    b[0x80..0x84].copy_from_slice(b"PE\0\0");
    b[0x84..0x86].copy_from_slice(&maquina.to_le_bytes());
    b[0x80 + 92..0x80 + 94].copy_from_slice(&subsistema.to_le_bytes());
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distingue_lo_que_puede_ir_de_lo_que_no() {
        let base = std::env::temp_dir().join(format!("undaload-pe-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        let de = |b: &[u8]| {
            let r = base.join("x.exe");
            std::fs::write(&r, b).expect("escribir");
            leer(&r)
        };
        let pe = |procesador, clase| {
            Some(Ejecutable::Pe(Cabecera {
                procesador,
                clase,
                biblioteca: false,
            }))
        };
        assert_eq!(
            de(&de_mentira(0x8664, 2)),
            pe(Procesador::X64, Clase::Ventanas)
        );
        assert_eq!(
            de(&de_mentira(0x014c, 3)),
            pe(Procesador::X86, Clase::Consola)
        );
        assert_eq!(
            de(&de_mentira(0x8664, 1)),
            pe(Procesador::X64, Clase::Controlador)
        );
        let mut viejo = de_mentira(0x014c, 2);
        viejo[0x80..0x84].copy_from_slice(b"NE\0\0");
        assert_eq!(de(&viejo), Some(Ejecutable::DeAntes));
        assert_eq!(de(b"MZ"), None);
        assert_eq!(de(&[b'M'; 80]), None);
        // Una dirección que se sale del archivo no lee nada de fuera.
        let mut lejos = de_mentira(0x8664, 2);
        lejos[60..64].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(de(&lejos), Some(Ejecutable::DeAntes));
        let _ = std::fs::remove_dir_all(base);
    }
}
