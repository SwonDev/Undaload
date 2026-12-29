//! Libros, documentos y fichas: lo hace `undaload-lectura`, que no sabe de archivos ni de procesos. Aquí se le
//! da el archivo abierto y se guarda lo leído, porque detrás vienen sus láminas de una en una.

use std::fs::File;
use std::io::{BufReader, Read, Result as DeES, Seek, SeekFrom};
use std::os::unix::fs::FileExt as _;
use std::sync::Arc;

use undaload_lectura::djvu::Djvu;
use undaload_lectura::malla::Malla;
use undaload_lectura::postscript;
use undaload_lectura::xps;
use undaload_lectura::zim::PorSitio;
use undaload_lectura::{Falla, Ficha, Lectura, Ole, ParteLarga, Partes};
use undaload_melodia as melodia;

use super::Paro;
use super::imagen::Fuente;
use super::svg;
use crate::mensajes::{DatosPdf, Fallo, IrPdf, PaginaPdf, PuntoPdf};

/// El archivo con un cursor propio: el del sistema se comparte con la app y con los demás hilos.
struct Cursor {
    archivo: Arc<File>,
    va: u64,
    paro: Paro,
}

impl Read for Cursor {
    fn read(&mut self, donde: &mut [u8]) -> DeES<usize> {
        self.paro
            .seguir()
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::Other))?;
        let leidos = self.archivo.read_at(donde, self.va)?;
        self.va += leidos as u64;
        Ok(leidos)
    }
}

impl Seek for Cursor {
    fn seek(&mut self, a: SeekFrom) -> DeES<u64> {
        let (desde, cuanto) = match a {
            SeekFrom::Start(n) => (n, 0),
            SeekFrom::Current(n) => (self.va, n),
            SeekFrom::End(n) => (self.archivo.metadata()?.len(), n),
        };
        self.va = desde
            .checked_add_signed(cuanto)
            .ok_or(std::io::ErrorKind::InvalidInput)?;
        Ok(self.va)
    }
}

/// El archivo por trozos, sin leer más que lo que se pide: una enciclopedia ocupa cien gigas.
pub(super) struct PorTrozos<'a> {
    archivo: &'a File,
    paro: &'a Paro,
}

impl<'a> PorTrozos<'a> {
    pub(super) fn de(archivo: &'a File, paro: &'a Paro) -> Self {
        Self { archivo, paro }
    }
}

impl PorSitio for PorTrozos<'_> {
    fn leer_en(&self, b: &mut [u8], pos: u64) -> DeES<()> {
        self.paro
            .seguir()
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::Other))?;
        self.archivo.read_exact_at(b, pos)
    }

    fn mide(&self) -> DeES<u64> {
        Ok(self.archivo.metadata()?.len())
    }
}

/// Memoria que se le deja a XZ. Los de Kiwix piden menos de setenta megas.
const MEMORIA_XZ: u64 = 256 << 20;

/// Deshace XZ, que llevan las enciclopedias de antes de 2021.
pub(super) fn de_xz<'a>(b: Box<dyn Read + 'a>) -> DeES<Box<dyn Read + 'a>> {
    let flujo = liblzma::stream::Stream::new_stream_decoder(MEMORIA_XZ, 0)?;
    Ok(Box::new(liblzma::read::XzDecoder::new_stream(b, flujo)))
}

fn cursor(archivo: &Arc<File>, paro: &Paro) -> BufReader<Cursor> {
    BufReader::with_capacity(
        64 << 10,
        Cursor {
            archivo: Arc::clone(archivo),
            va: 0,
            paro: paro.clone(),
        },
    )
}

pub(super) fn fallo(f: Falla, paro: &Paro) -> Fallo {
    paro.seguir().err().unwrap_or_else(|| en_claro(f))
}

pub(super) fn en_claro(f: Falla) -> Fallo {
    match f {
        Falla::NoEs => Fallo::Desconocido,
        Falla::Danado => Fallo::Danado,
        Falla::Demasiado => Fallo::Demasiado,
        Falla::ConDrm => Fallo::ConDrm,
        Falla::ConClave => Fallo::ConClave,
        Falla::Vacio => Fallo::Vacio,
        Falla::FaltaOtro => Fallo::FaltaOtro,
        Falla::SinSoporte => Fallo::SinSoporte,
    }
}

/// Ejecuta un PostScript y deja en `sitio` el PDF que sale. Nada si no hay manera pero lleva dentro su vista previa, que
/// es lo que se enseña entonces.
pub(super) fn de_postscript(archivo: &File, sitio: File) -> Result<Option<File>, Fallo> {
    let b = super::documento::entero(archivo, postscript::MAX_ARCHIVO)?;
    let pdf = match postscript::a_pdf(&b) {
        Ok(pdf) => pdf,
        // Aquí lo que se pasa es el tiempo: el tamaño ya se ha mirado.
        Err(Falla::Demasiado) => return Err(Fallo::Tarda),
        Err(_) if postscript::previa(&b).is_some() => return Ok(None),
        Err(f) => return Err(en_claro(f)),
    };
    sitio.write_all_at(&pdf, 0).map_err(|_| Fallo::Demasiado)?;
    Ok(Some(sitio))
}

/// ¿Es un XPS? Por fuera es un ZIP, y mirarlo por dentro cuesta: solo si se llama así.
pub(super) fn es_xps(archivo: &Arc<File>, principio: &[u8], nombre: &str) -> bool {
    principio.starts_with(b"PK")
        && xps::se_llama(nombre)
        && xps::lo_es(&mut cursor(archivo, &Paro::default()))
}

/// Deja en `sitio` el PDF que sale de un XPS. Sus imágenes las abre macOS, con no más de `puntos` cada una.
pub(super) fn de_xps(archivo: &Arc<File>, sitio: File, puntos: usize) -> Result<File, Fallo> {
    let mut fotos = |b: &[u8]| {
        let m = Fuente::de_bytes(b)
            .and_then(|f| f.decodificar(0, 1.0, puntos))
            .ok()?;
        let mut color = Vec::with_capacity(m.puntos.len() / 4 * 3);
        let mut opaco = Vec::new();
        for [azul, verde, rojo, a] in m.puntos.as_chunks::<4>().0 {
            // Vienen con lo opaco ya multiplicado.
            let suelto = |c: u8| match a {
                0 | 255 => c,
                a => (u32::from(c) * 255 / u32::from(*a)).min(255) as u8,
            };
            color.extend([suelto(*rojo), suelto(*verde), suelto(*azul)]);
            if m.transparente {
                opaco.push(*a);
            }
        }
        Some(xps::Puntos {
            ancho: m.ancho as u32,
            alto: m.alto as u32,
            color,
            opaco: m.transparente.then_some(opaco),
        })
    };
    let pdf = xps::a_pdf(&mut cursor(archivo, &Paro::default()), &mut fotos).map_err(en_claro)?;
    sitio.write_all_at(&pdf, 0).map_err(|_| Fallo::Demasiado)?;
    Ok(sitio)
}

/// Deja en `sitio` un PDF con las páginas de un dibujo, que llegan en SVG: así se amplían, se buscan y se imprimen.
pub(super) fn de_dibujos(archivo: &Arc<File>, sitio: File, nombre: &str) -> Result<File, Fallo> {
    let hojas = undaload_lectura::dibujos::paginas(&mut cursor(archivo, &Paro::default()), nombre)
        .map_err(en_claro)?
        .ok_or(Fallo::Desconocido)?;
    let hojas = hojas.into_iter().map(|h| (h.ancho, h.alto, h.svg));
    svg::en_pdf(hojas, &sitio)?;
    Ok(sitio)
}

pub(super) fn leer(archivo: &Arc<File>, nombre: &str, paro: &Paro) -> Result<Lectura, Fallo> {
    undaload_lectura::leer(&mut cursor(archivo, paro), nombre).map_err(|f| fallo(f, paro))
}

/// Los bytes de una lámina de un libro ya leído.
pub(super) fn lamina(
    archivo: &Arc<File>,
    leido: &Lectura,
    cual: u32,
    paro: &Paro,
) -> Result<Vec<u8>, Fallo> {
    let Lectura::Libro(libro) = leido else {
        return Err(Fallo::NoEsta);
    };
    undaload_lectura::recurso(&mut cursor(archivo, paro), libro, cual).map_err(|f| fallo(f, paro))
}

/// El mismo EPUB, como lo quieren los Kobo. De otra cosa, nada.
pub(super) fn para_kobo(archivo: &Arc<File>, paro: &Paro) -> Result<Vec<u8>, Fallo> {
    let seguir = || paro.seguir().is_ok();
    undaload_lectura::escribir::para_kobo(&mut cursor(archivo, paro), &seguir)
        .map_err(|f| fallo(f, paro))
}

pub(super) fn malla(
    archivo: &Arc<File>,
    nombre: &str,
    vecino: Option<(String, Vec<u8>)>,
) -> Result<Malla, Fallo> {
    let vecino = vecino.as_ref().map(|(como, b)| (como.as_str(), &b[..]));
    undaload_lectura::malla::leer(&mut cursor(archivo, &Paro::default()), nombre, vecino)
        .map_err(en_claro)
}

pub(super) fn dibujar(archivo: &Arc<File>, nombre: &str) -> Result<String, Fallo> {
    undaload_lectura::dibujar(&mut cursor(archivo, &Paro::default()), nombre).map_err(en_claro)
}

/// Una imagen que macOS no conoce, en otra que sí.
pub(super) fn traducir(
    archivo: &Arc<File>,
    principio: &[u8],
    nombre: &str,
) -> Result<Option<Vec<u8>>, Fallo> {
    let mut suyo = cursor(archivo, &Paro::default());
    undaload_lectura::traducir(&mut suyo, principio, nombre).map_err(en_claro)
}

pub(super) fn que_lleva(archivo: &Arc<File>, paro: &Paro) -> Ficha {
    let mut f = undaload_lectura::mirar(&mut cursor(archivo, paro));
    // De la música que no se sabe tocar, lo que dice de sí.
    let mut b = vec![0; 4096];
    let hay = archivo.read_at(&mut b, 0).unwrap_or(0);
    b.truncate(hay);
    if melodia::que_es(&b, "").is_some()
        && let Ok(c) = {
            b.clear();
            let _ = cursor(archivo, paro)
                .take(melodia::MAX_ARCHIVO)
                .read_to_end(&mut b);
            melodia::mirar(&b, "")
        }
    {
        f.tipo = c.formato;
        let titulo = c.pistas.first().map_or("", |p| &p.titulo);
        for (nombre, valor) in [
            ("Título", titulo),
            ("Juego o disco", &c.album),
            ("Autor", &c.autor),
            ("Derechos", &c.derechos),
            ("Necesita", &c.aparte),
        ] {
            if !valor.is_empty() {
                f.dato(nombre, valor);
            }
        }
        f.lista.clear();
    }
    f
}

pub(super) fn previa(archivo: &Arc<File>, paro: &Paro) -> Result<Option<Vec<u8>>, Fallo> {
    let mut principio = [0; 64];
    let hay = archivo
        .read_at(&mut principio, 0)
        .map_err(|_| Fallo::Danado)?;
    undaload_lectura::previa(&mut cursor(archivo, paro), &principio[..hay])
        .map_err(|f| fallo(f, paro))
}

pub(super) fn es_word(archivo: &Arc<File>, paro: &Paro) -> bool {
    undaload_lectura::que_ole(&mut cursor(archivo, paro)) == Some(Ole::Word)
}

pub(super) fn datos_de_djvu(d: &Djvu) -> DatosPdf {
    let indice = d
        .indice()
        .into_iter()
        .map(|(titulo, nivel, pagina)| PuntoPdf {
            titulo,
            nivel,
            ir: pagina.map(|pagina| IrPdf { pagina, y: 0.0 }),
        });
    DatosPdf {
        se_copia: true,
        indice: indice.collect(),
        ..DatosPdf::default()
    }
}

pub(super) fn pagina_de_djvu(d: &Djvu, cual: u32) -> Result<PaginaPdf, Fallo> {
    let e = d.escrito(cual).map_err(en_claro)?;
    Ok(PaginaPdf {
        texto: e.texto,
        letras: e.letras,
        ..PaginaPdf::default()
    })
}

pub(super) fn partes(archivo: &Arc<File>, paro: &Paro) -> Result<Partes, Fallo> {
    Partes::de(&mut cursor(archivo, paro), &|| paro.seguir().is_ok()).map_err(|f| fallo(f, paro))
}

pub(super) fn tramo(
    archivo: &Arc<File>,
    partes: &Partes,
    nombre: &str,
    cual: u32,
    con: Option<&str>,
    paro: &Paro,
) -> Result<ParteLarga, Fallo> {
    let seguir = || paro.seguir().is_ok();
    partes
        .leer(&mut cursor(archivo, paro), nombre, cual, con, &seguir)
        .map_err(|f| match f {
            // No es que no se sepa leer: es que no está.
            Falla::NoEs => Fallo::NoEsta,
            f => fallo(f, paro),
        })
}
