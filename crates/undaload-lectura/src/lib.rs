//! Los lectores de libros, documentos y fichas: de los bytes de un archivo a texto con estructura. Y al revés, en
//! [`escribir`]: un libro ya leído, en un EPUB o en un MOBI.
//!
//! Aquí no se abre nada ni se pinta nada. Quien llama es el taller, un proceso encerrado, y pasa el archivo
//! ya abierto; lo que sale ([`Lectura`]) es lo único que ve la app. Todo lo que entra es hostil: cada
//! lector tiene topes de tamaño, de número y de profundidad, y ninguno se llama a sí mismo sin límite.

#![forbid(unsafe_code)]

#[cfg(test)]
use undaload_encierro as _;

#[macro_use]
extern crate undaload_idioma;

mod access;
mod agenda;
mod antiguos;
mod arbol;
mod calculo;
mod chm;
mod correo;
mod css;
mod datos;
pub mod dibujos;
pub mod djvu;
mod entidades;
mod epub;
pub mod escribir;
mod fb2;
mod fichas;
mod formula;
mod guardada;
mod hancom;
mod hondo;
mod html;
mod imagen;
mod indesign;
mod largo;
mod letra;
pub mod malla;
mod mapa;
mod markdown;
mod mobi;
mod modelo;
pub mod nombres;
mod obra;
mod odg;
mod ofimatica;
mod ole;
mod paquete;
pub mod postscript;
mod rareza;
mod revisar;
mod rtf;
pub mod silabas;
mod sqlite;
mod subtitulos;
mod texto;
mod trazos;
mod vsdx;
pub mod xps;
pub mod zim;

use std::fmt;
use std::io::{Read, Seek, SeekFrom};

use serde::{Deserialize, Serialize};

pub use datos::{Json, Nudo, Tabla, Valor, numero};
pub use fichas::{Dato, Ficha};
pub use hondo::mirar;
pub use largo::{ParteLarga, Partes};
pub use modelo::{
    Alinea, Bloque, Capitulo, Celda, Clase, Destino, Enlace, Hoja, Libro, Medio, Parrafo, Punto,
    Recurso, Sitio, Texto, Tramo, estilo, letras_de_fila,
};
pub use ole::Ole;
pub use rareza::{con_dibujo_entero, previa, traducir};
pub use subtitulos::{Frase, Subtitulos, a_srt};

/// Lo más que se lee de un documento entero: un libro con todas sus láminas cabe de sobra.
pub const MAX_ARCHIVO: u64 = 1 << 30;
/// Texto que se saca de un documento, en bytes.
pub(crate) const MAX_TEXTO: usize = 48 << 20;
/// Párrafos, imágenes y tablas de un documento.
pub(crate) const MAX_BLOQUES: usize = 400_000;
/// Un archivo de texto más largo que esto se enseña hasta aquí, y se dice.
pub(crate) const MAX_PLANO: u64 = 32 << 20;

/// De un buzón entero, lo primero.
const MAX_CORREO: u64 = 256 << 20;

/// De dónde se lee.
pub trait Fuente: Read + Seek {}
impl<T: Read + Seek> Fuente for T {}

/// ¿Es un dibujo de Windows, WMF o EMF?
#[must_use]
pub fn es_de_windows(cabeza: &[u8]) -> bool {
    trazos::lo_es(cabeza)
}

/// Un mapa, un plano o un dibujo de los que macOS no conoce, como un SVG.
///
/// # Errors
/// Si no es nada de esto, está dañado o no trae ni un punto.
pub fn dibujar(fuente: &mut dyn Fuente, nombre: &str) -> Result<String, Falla> {
    let mut cabeza = Vec::new();
    fuente.rewind()?;
    Read::take(&mut *fuente, 128).read_to_end(&mut cabeza)?;
    if trazos::lo_es(&cabeza) {
        return trazos::dibujar(fuente);
    }
    mapa::dibujar(fuente, nombre)
}

/// Lo que se ha leído.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Lectura {
    /// Un libro o un documento que se lee seguido.
    Libro(Box<Libro>),
    /// Una enciclopedia, abierta por su portada.
    Enciclopedia(Box<zim::Abierta>),
    /// Texto tal cual, con su lengua si es código.
    Texto(Texto),
    /// Filas y columnas; una hoja de cálculo trae varias hojas.
    Hojas(Vec<Hoja>),
    /// Un JSON, desplegado en líneas.
    Json(Json),
    /// Los subtítulos de un vídeo.
    Subtitulos(Subtitulos),
    /// De lo que no se lee, lo que se sabe.
    Ficha(Ficha),
}

/// Por qué no se ha podido leer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Falla {
    /// No es nada que se lea aquí.
    NoEs,
    /// Está dañado o incompleto.
    Danado,
    /// Pasa de los límites.
    Demasiado,
    /// Está protegido con DRM.
    ConDrm,
    /// Tiene contraseña.
    ConClave,
    /// No trae nada que leer.
    Vacio,
    /// Lo suyo va en otro archivo, que no está a su lado.
    FaltaOtro,
    /// Usa una forma de comprimir que no se sabe leer.
    SinSoporte,
}

impl fmt::Display for Falla {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoEs => "no es un formato que se pueda leer aquí",
            Self::Danado => "está dañado o incompleto",
            Self::Demasiado => "es demasiado grande para abrirlo con seguridad",
            Self::ConDrm => {
                "tiene protección de copia (DRM): solo se abre con la app y la cuenta con las que se compró"
            }
            Self::ConClave => "tiene contraseña",
            Self::Vacio => "no trae nada que leer",
            Self::FaltaOtro => "le falta otro archivo, que va a su lado",
            Self::SinSoporte => "usa una forma de comprimir que no se puede leer aquí",
        })
    }
}

impl std::error::Error for Falla {}

impl From<std::io::Error> for Falla {
    fn from(_: std::io::Error) -> Self {
        Self::Danado
    }
}

pub(crate) type Res<T> = Result<T, Falla>;

/// Ocho bytes desde `i`, con el menor delante.
pub(crate) fn n64(b: &[u8], i: usize) -> Res<u64> {
    let s = b.get(i..i + 8).ok_or(Falla::Danado)?;
    s.try_into()
        .map(u64::from_le_bytes)
        .map_err(|_| Falla::Danado)
}

/// Los `n` bytes que hay en `va`, que se queda detrás. Si no están todos, el archivo está dañado y `va` no se mueve.
pub(crate) fn trozo<'a>(b: &'a [u8], va: &mut usize, n: usize) -> Res<&'a [u8]> {
    let hasta = va.checked_add(n).ok_or(Falla::Danado)?;
    let t = b.get(*va..hasta).ok_or(Falla::Danado)?;
    *va = hasta;
    Ok(t)
}

/// Lee un documento. `nombre` solo decide cuando lo de dentro no lo dice: un texto puede ser Markdown,
/// código o una tabla.
///
/// # Errors
/// Si no es de los que se leen aquí, está dañado, protegido o pasa de los límites.
pub fn leer(fuente: &mut dyn Fuente, nombre: &str) -> Result<Lectura, Falla> {
    let mut lectura = segun_lo_que_sea(fuente, nombre)?;
    if let Lectura::Libro(l) = &mut lectura
        && l.comienzo == Sitio::default()
    {
        l.buscar_comienzo(None);
    }
    Ok(lectura)
}

fn segun_lo_que_sea(fuente: &mut dyn Fuente, nombre: &str) -> Res<Lectura> {
    let tamano = fuente.seek(SeekFrom::End(0))?;
    let mut cabeza = vec![0; 4096.min(usize::try_from(tamano).unwrap_or(4096))];
    fuente.rewind()?;
    fuente.read_exact(&mut cabeza)?;
    fuente.rewind()?;
    let extension = extension(nombre);
    if let Some(ficha) = fichas::leer(fuente, &cabeza, tamano, &extension)? {
        return Ok(Lectura::Ficha(ficha));
    }
    if cabeza.starts_with(ole::MARCA) {
        return de_ole(fuente);
    }
    if cabeza.starts_with(sqlite::MARCA) {
        return sqlite::leer(fuente);
    }
    if antiguos::es_write(&cabeza) {
        let todo = entero(fuente, tamano, antiguos::MAX_ARCHIVO)?;
        return Ok(Lectura::Libro(Box::new(antiguos::write(&todo)?)));
    }
    if access::lo_es(&cabeza) {
        return access::leer(entero(fuente, tamano, access::MAX_ARCHIVO)?);
    }
    if cabeza.starts_with(chm::MARCA) {
        let todo = entero(fuente, tamano, MAX_ARCHIVO)?;
        return Ok(Lectura::Libro(Box::new(chm::leer(&todo)?)));
    }
    if extension == "dbf" {
        return sqlite::dbf(&entero(fuente, tamano, 256 << 20)?);
    }
    if cabeza.starts_with(b"PK\x03\x04") {
        if tamano > MAX_ARCHIVO {
            return Err(Falla::Demasiado);
        }
        let mut p = paquete::Paquete::abrir(fuente)?;
        // Antes que nada: su índice está puesto como el de un EPUB.
        if hancom::lo_es(&mut p) {
            return Ok(Lectura::Libro(Box::new(hancom::de_paquete(&mut p)?)));
        }
        if let Ok(ruta) = epub::donde_esta_el_opf(&mut p)
            && (ruta.ends_with(".xml") || ruta.ends_with(".musicxml"))
            && let Some(ficha) = p.texto(&ruta).ok().and_then(|t| fichas::partitura(&t))
        {
            return Ok(Lectura::Ficha(ficha));
        }
        if epub::es(&mut p) {
            return Ok(Lectura::Libro(Box::new(epub::leer(&mut p)?)));
        }
        if fb2::unico(&p).is_some() {
            return Ok(Lectura::Libro(Box::new(fb2::de_paquete(&mut p)?)));
        }
        if let Some(suya) = epub::de_calibre(&p) {
            return match suya {
                epub::DeCalibre::Pagina => Ok(Lectura::Libro(Box::new(epub::leer(&mut p)?))),
                epub::DeCalibre::Texto(ruta) => {
                    let (contenido, codificacion) = texto::descifrar(&p.leer(&ruta, MAX_PLANO)?);
                    texto::leer(contenido, codificacion, false, "txt")
                }
            };
        }
        if p.tiene("xl/workbook.bin") {
            drop(p);
            fuente.rewind()?;
            return calculo::xlsb(fuente);
        }
        if indesign::lo_es(&mut p) {
            return Ok(Lectura::Libro(Box::new(indesign::leer(&mut p)?)));
        }
        return ofimatica::leer(&mut p);
    }
    if mobi::es(&cabeza) {
        let todo = entero(fuente, tamano, MAX_ARCHIVO)?;
        return Ok(Lectura::Libro(Box::new(mobi::leer(&todo)?)));
    }
    if cabeza.starts_with(b"{\\rtf") {
        let todo = entero(fuente, tamano, MAX_ARCHIVO.min(256 << 20))?;
        return Ok(Lectura::Libro(Box::new(rtf::leer(&todo)?)));
    }
    if correo::es_buzon(&cabeza) || matches!(extension.as_str(), "eml" | "emlx" | "mbox") {
        let mut todo = Vec::new();
        fuente.take(MAX_CORREO).read_to_end(&mut todo)?;
        return Ok(Lectura::Libro(Box::new(correo::leer(
            &todo,
            tamano > MAX_CORREO,
        )?)));
    }
    if matches!(extension.as_str(), "mht" | "mhtml") {
        let todo = entero(fuente, tamano, 256 << 20)?;
        return Ok(Lectura::Libro(Box::new(correo::pagina(&todo)?)));
    }
    if guardada::lo_es(&cabeza) || extension == "webarchive" {
        let suya = guardada::pagina(&entero(fuente, tamano, 256 << 20)?)?;
        return texto::leer(
            texto::descifrar_marcado(&suya),
            "UTF-8".to_owned(),
            false,
            "html",
        );
    }
    if !texto::parece(&cabeza) {
        return Err(Falla::NoEs);
    }
    if extension == "fb2" || fb2::parece(&cabeza) {
        let todo = entero(fuente, tamano, 256 << 20)?;
        return Ok(Lectura::Libro(Box::new(fb2::leer(&todo)?)));
    }
    let mut todo = Vec::new();
    fuente.take(MAX_PLANO).read_to_end(&mut todo)?;
    let recortado = tamano > MAX_PLANO;
    let (contenido, codificacion) = texto::descifrar(&todo);
    drop(todo);
    // Si no trae nada escrito, al menos se ve cómo está hecho.
    if !recortado
        && let Some(suyo) = ofimatica::de_uno_solo(&contenido)
        && suyo != Err(Falla::Vacio)
    {
        return suyo;
    }
    texto::leer(contenido, codificacion, recortado, &extension)
}

/// Lo que va en el envoltorio de Office de antes de 2007: aquí se leen Excel y Outlook.
fn de_ole(fuente: &mut dyn Fuente) -> Res<Lectura> {
    let mut partes = ole::abrir(fuente)?;
    match ole::que_es(&partes) {
        ole::Ole::Cifrado => Err(Falla::ConClave),
        ole::Ole::Correo => Ok(Lectura::Libro(Box::new(correo::de_outlook(&mut partes)?))),
        ole::Ole::Excel => {
            drop(partes);
            fuente.rewind()?;
            calculo::xls(fuente)
        }
        ole::Ole::Otro if hancom::es_de_ole(&partes) => {
            Ok(Lectura::Libro(Box::new(hancom::de_ole(&mut partes)?)))
        }
        ole::Ole::Otro if antiguos::es_works(&mut partes) => {
            Ok(Lectura::Libro(Box::new(antiguos::works(&mut partes)?)))
        }
        ole::Ole::Word | ole::Ole::PowerPoint | ole::Ole::Otro => Err(Falla::NoEs),
    }
}

/// Qué documento de Office de los de antes es, si lo es.
#[must_use]
pub fn que_ole(fuente: &mut dyn Fuente) -> Option<Ole> {
    ole::abrir(fuente).ok().map(|p| ole::que_es(&p))
}

/// Lee un RTF que ha salido de otro documento, que se llama `formato`. Sus imágenes no se pueden pedir después.
///
/// # Errors
/// Si está dañado o no trae nada.
pub fn de_rtf(b: &[u8], formato: &str) -> Result<Lectura, Falla> {
    let mut libro = rtf::leer(b)?;
    libro.formato = formato.to_owned();
    if !libro.recursos.is_empty() {
        libro.recursos.clear();
        for c in &mut libro.capitulos {
            c.bloques.retain(|b| !matches!(b, Bloque::Imagen { .. }));
        }
        libro.reparos.push("se lee sin sus imágenes".to_owned());
    }
    Ok(Lectura::Libro(Box::new(libro)))
}

/// Los bytes de una imagen que va dentro de un libro.
///
/// # Errors
/// Si el documento no la trae o no se puede sacar.
pub fn recurso(fuente: &mut dyn Fuente, libro: &Libro, cual: u32) -> Result<Vec<u8>, Falla> {
    let r = libro.recursos.get(cual as usize).ok_or(Falla::NoEs)?;
    let mut cabeza = [0; 8];
    fuente.rewind()?;
    fuente.read_exact(&mut cabeza)?;
    fuente.rewind()?;
    if cabeza.starts_with(b"PK\x03\x04") {
        let mut p = paquete::Paquete::abrir(fuente)?;
        if let Some(fb2) = fb2::unico(&p) {
            let todo = p.leer(&fb2, paquete::MAX_PIEZA)?;
            return fb2::recurso(&todo, &r.nombre);
        }
        if let Some(dibujo) = epub::dibujo_de(&mut p, &r.nombre) {
            return dibujo;
        }
        return p.leer(&r.nombre, paquete::MAX_PIEZA);
    }
    if cabeza == ole::MARCA && r.nombre.contains("/BinData/") {
        return hancom::recurso(fuente, &r.nombre);
    }
    let tamano = fuente.seek(SeekFrom::End(0))?;
    fuente.rewind()?;
    let todo = entero(fuente, tamano, MAX_ARCHIVO)?;
    if todo.starts_with(chm::MARCA) {
        return chm::recurso(&todo, &r.nombre);
    }
    if libro.formato.contains("orreo") || libro.formato == "Página web guardada" {
        return correo::recurso(&todo, &r.nombre);
    }
    if mobi::es(&todo) {
        mobi::recurso(&todo, &r.nombre)
    } else if todo.starts_with(b"{\\rtf") {
        rtf::recurso(&todo, &r.nombre)
    } else {
        fb2::recurso(&todo, &r.nombre)
    }
}

fn entero(fuente: &mut dyn Fuente, tamano: u64, tope: u64) -> Res<Vec<u8>> {
    if tamano > tope {
        return Err(Falla::Demasiado);
    }
    let mut todo = Vec::new();
    fuente.take(tope).read_to_end(&mut todo)?;
    Ok(todo)
}

/// La extensión en minúsculas; de «libro.fb2.zip», «fb2» es cosa de quien mira dentro.
fn extension(nombre: &str) -> String {
    nombre
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod pruebas;
