//! Lo que dice un audio de sí mismo, y su carátula.

use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result as Leido, Seek, SeekFrom};
use std::os::unix::fs::FileExt as _;

use undaload_etiquetas::{Cambios, Etiquetas, Fallo as SinEtiquetas};

use super::Paro;
use super::documento::Documento;
use super::imagen::Fuente;
use super::lamina::Superficie;
use crate::mensajes::{Fallo, Pintar};

/// Lo más grande que se pinta una carátula.
const LADO_MAXIMO: u32 = 2048;

/// Lee un archivo por donde se le diga sin mover su cursor, que es de todos los que lo tienen abierto.
struct Lector<'a> {
    archivo: &'a File,
    sitio: u64,
}

impl Read for Lector<'_> {
    fn read(&mut self, donde: &mut [u8]) -> Leido<usize> {
        let leidos = self.archivo.read_at(donde, self.sitio)?;
        self.sitio += leidos as u64;
        Ok(leidos)
    }
}

impl Seek for Lector<'_> {
    fn seek(&mut self, a: SeekFrom) -> Leido<u64> {
        let sitio = match a {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.sitio.checked_add_signed(n),
            SeekFrom::End(n) => self.archivo.metadata()?.len().checked_add_signed(n),
        };
        self.sitio = sitio.ok_or_else(|| Error::from(ErrorKind::InvalidInput))?;
        Ok(self.sitio)
    }
}

fn lector(archivo: &File) -> Lector<'_> {
    Lector { archivo, sitio: 0 }
}

fn en_claro(fallo: SinEtiquetas) -> Fallo {
    match fallo {
        SinEtiquetas::Desconocido => Fallo::Desconocido,
        SinEtiquetas::Danado => Fallo::Danado,
        SinEtiquetas::NoSeEscribe => Fallo::NoSeGuarda,
    }
}

pub(super) fn leer(archivo: &File) -> Result<Etiquetas, Fallo> {
    undaload_etiquetas::leer(lector(archivo)).map_err(en_claro)
}

/// La carátula en un cuadrado: de una que no lo es, el centro.
pub(super) fn caratula(
    archivo: &File,
    lado: u32,
    paro: &Paro,
    presupuesto: usize,
) -> Result<Superficie, Fallo> {
    let bytes = undaload_etiquetas::caratula(lector(archivo))
        .map_err(en_claro)?
        .ok_or(Fallo::NoEsta)?;
    paro.seguir()?;
    let medida = Fuente::de_bytes(&bytes)?.cabecera(0)?.medida();
    let (ancho, alto) = (f64::from(medida.ancho), f64::from(medida.alto));
    let menor = ancho.min(alto);
    if menor < 1.0 {
        return Err(Fallo::Danado);
    }
    let (w, h) = (menor / ancho, menor / alto);
    let lado = lado.clamp(1, LADO_MAXIMO);
    let que = Pintar {
        zona: [(1.0 - w) / 2.0, (1.0 - h) / 2.0, w, h],
        ..Pintar::entera(0, lado, lado)
    };
    Documento::pintar_bytes(&bytes, &que, paro, presupuesto)
}

/// Escribe en una copia que ha hecho la app. Su cursor sí se mueve: es solo de aquí.
pub(super) fn escribir(copia: &File, cambios: &Cambios) -> Result<Etiquetas, Fallo> {
    let mut copia = copia.try_clone().map_err(|_| Fallo::NoSeGuarda)?;
    let como_queda = undaload_etiquetas::escribir(&mut copia, cambios).map_err(en_claro)?;
    copia.sync_all().map_err(|_| Fallo::NoSeGuarda)?;
    Ok(como_queda)
}
