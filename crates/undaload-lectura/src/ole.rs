//! El envoltorio de Office de antes de 2007 y de Outlook: un archivo con carpetas dentro. Qué es lo dicen ellas, y
//! no la extensión.

use std::io::{Read as _, Seek};

use cfb::CompoundFile;

use crate::fichas::{Dato, Ficha, peso};
use crate::{Falla, Fuente, Res};

pub(crate) const MARCA: &[u8] = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1";
/// Lo más que se saca de una de sus partes.
const MAX_PARTE: u64 = 256 << 20;
const MAX_PARTES: usize = 20_000;

/// Qué documento va en el envoltorio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ole {
    /// Word de 97 a 2003.
    Word,
    /// Excel de 95 a 2003.
    Excel,
    /// PowerPoint de 97 a 2003.
    PowerPoint,
    /// Un correo de Outlook.
    Correo,
    /// Un documento de Office de ahora, con contraseña.
    Cifrado,
    /// Otra cosa: Visio, Publisher, un instalador…
    Otro,
}

pub(crate) type Partes<'a> = CompoundFile<&'a mut dyn Fuente>;

pub(crate) fn abrir(fuente: &mut dyn Fuente) -> Res<Partes<'_>> {
    fuente.rewind()?;
    CompoundFile::open(fuente).map_err(|_| Falla::Danado)
}

pub(crate) fn que_es(partes: &Partes<'_>) -> Ole {
    let hay = |ruta: &str| partes.exists(ruta);
    if hay("/EncryptedPackage") {
        Ole::Cifrado
    } else if hay("/WordDocument") {
        Ole::Word
    } else if hay("/Workbook") || hay("/Book") {
        Ole::Excel
    } else if hay("/PowerPoint Document") {
        Ole::PowerPoint
    } else if hay("/__properties_version1.0") {
        Ole::Correo
    } else {
        Ole::Otro
    }
}

/// Una de sus partes, entera. Nada si no está o no se puede leer.
pub(crate) fn parte<F: std::io::Read + Seek>(
    partes: &mut CompoundFile<F>,
    ruta: &str,
) -> Option<Vec<u8>> {
    let dentro = partes.open_stream(ruta).ok()?;
    if dentro.len() > MAX_PARTE {
        return None;
    }
    let mut b = Vec::new();
    dentro.take(MAX_PARTE).read_to_end(&mut b).ok()?;
    Some(b)
}

/// Lo que se puede contar de uno que no se lee: qué partes tiene y quién lo hizo.
pub(crate) fn ficha(partes: &mut Partes<'_>) -> Ficha {
    let mut f = Ficha::nueva(match que_es(partes) {
        Ole::Word => t!("Documento de Word"),
        Ole::Excel => t!("Hoja de cálculo de Excel"),
        Ole::PowerPoint => t!("Presentación de PowerPoint"),
        Ole::Correo => t!("Correo de Outlook"),
        Ole::Cifrado => t!("Documento de Office con contraseña"),
        Ole::Otro if partes.exists("/VisioDocument") => t!("Dibujo de Visio"),
        Ole::Otro if partes.exists("/Quill") => t!("Publicación de Publisher"),
        Ole::Otro if partes.exists("/HwpSummaryInformation") || partes.exists("/BodyText") => {
            t!("Documento de Hangul")
        }
        Ole::Otro => t!("Documento compuesto"),
    });
    if let Some(b) = parte(partes, "/\u{5}SummaryInformation") {
        for (cual, valor) in resumen(&b) {
            match cual {
                2 => f.titulo = Some(valor),
                3 => f.dato(t!("Tema"; "de un documento"), valor),
                4 => f.dato(t!("Autor"), valor),
                6 => f.dato(t!("Comentarios"; "de un documento"), valor),
                18 => f.dato(t!("Hecho con"), valor),
                _ => {}
            }
        }
    }
    let macros = partes.walk().take(MAX_PARTES).any(|e| {
        matches!(
            e.name(),
            "_VBA_PROJECT" | "_VBA_PROJECT_CUR" | "Macros" | "VBA"
        )
    });
    if macros {
        f.dato(t!("Macros"), t!("Sí. Aquí no se ejecutan"));
    }
    f.de_la_lista = t!("Lo que lleva dentro").to_owned();
    f.lista = partes
        .walk()
        .take(MAX_PARTES)
        .filter(|e| e.is_stream())
        .map(|e| Dato {
            nombre: crate::fichas::recortado(e.path().to_string_lossy().trim_start_matches('/')),
            valor: peso(e.len()),
        })
        .collect();
    f
}

/// Los textos de las propiedades de un documento, por su número.
fn resumen(b: &[u8]) -> Vec<(u32, String)> {
    let u32_en = |i: usize| -> Option<u32> {
        Some(u32::from_le_bytes(
            b.get(i..i.checked_add(4)?)?.try_into().ok()?,
        ))
    };
    let leer = || -> Option<Vec<(u32, String)>> {
        let base = u32_en(44)? as usize;
        let cuantas = u32_en(base.checked_add(4)?)?.min(200) as usize;
        let mut hay = Vec::new();
        for i in 0..cuantas {
            let cual = u32_en(base + 8 + i * 8)?;
            let donde = base.checked_add(u32_en(base + 12 + i * 8)? as usize)?;
            let (tipo, largo) = (u32_en(donde)?, u32_en(donde.checked_add(4)?)? as usize);
            let Some(crudo) = b.get(donde + 8..donde.checked_add(8)?.checked_add(largo)?) else {
                continue;
            };
            // VT_LPSTR: en la codificación de quien lo escribió.
            if tipo == 30 {
                let (texto, _) = crate::texto::descifrar(crudo.split(|b| *b == 0).next()?);
                let texto = crate::fichas::recortado(&texto);
                if !texto.is_empty() {
                    hay.push((cual, texto));
                }
            }
        }
        Some(hay)
    };
    leer().unwrap_or_default()
}
