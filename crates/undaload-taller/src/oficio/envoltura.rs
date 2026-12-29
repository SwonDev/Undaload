//! Quita la capa a un archivo suelto comprimido con algo que ni `tar` ni 7-Zip saben leer. Lo de dentro va
//! al archivo que abre la app.

use std::fs::File;
use std::io::{BufRead as _, BufReader, Read, Seek as _, SeekFrom, Write as _};

use super::Paro;
use crate::mensajes::{Envoltura, Fallo};

/// Lo que pasa de una vez.
const TROZO: usize = 256 << 10;
/// Lo que puede reservar LZIP para su diccionario: es el mayor que admite el formato.
const MEMORIA_LZIP: u64 = 640 << 20;

/// Escribe en `destino` lo que hay debajo, sin pasar de `maximo` bytes. Da cuánto es.
pub(super) fn quitar(
    cual: Envoltura,
    archivo: &File,
    maximo: u64,
    destino: &File,
    paro: &Paro,
) -> Result<u64, Fallo> {
    let mut suelto = archivo;
    suelto.seek(SeekFrom::Start(0)).map_err(|_| Fallo::Danado)?;
    let mut entra = BufReader::with_capacity(TROZO, archivo);
    match cual {
        Envoltura::Brotli => {
            let mut lector = brotli_decompressor::Decompressor::new(&mut entra, TROZO);
            verter(&mut lector, maximo, destino, paro, 0)
        }
        Envoltura::Lzip => {
            let flujo = liblzma::stream::Stream::new_lzip_decoder(MEMORIA_LZIP, 0)
                .map_err(|_| Fallo::SinSoporte)?;
            let mut lector = liblzma::bufread::XzDecoder::new_stream(&mut entra, flujo);
            verter(&mut lector, maximo, destino, paro, 0)
        }
        Envoltura::Lz4 => {
            // Puede llevar varios seguidos.
            let mut van = 0;
            while !entra.fill_buf().map_err(|_| Fallo::Danado)?.is_empty() {
                let mut lector = lz4_flex::frame::FrameDecoder::new(&mut entra);
                van = verter(&mut lector, maximo, destino, paro, van)?;
            }
            Ok(van)
        }
    }
}

fn verter(
    lector: &mut impl Read,
    maximo: u64,
    mut destino: &File,
    paro: &Paro,
    mut van: u64,
) -> Result<u64, Fallo> {
    let mut trozo = vec![0; TROZO];
    loop {
        paro.seguir()?;
        let n = lector.read(&mut trozo).map_err(|_| Fallo::Danado)?;
        if n == 0 {
            return Ok(van);
        }
        van += n as u64;
        if van > maximo {
            return Err(Fallo::Demasiado);
        }
        destino
            .write_all(&trozo[..n])
            .map_err(|_| Fallo::NoSeGuarda)?;
    }
}
