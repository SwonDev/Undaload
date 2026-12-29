//! Un ZIP por dentro, con topes: EPUB y Office lo son.

use std::collections::HashMap;
use std::io::Read as _;

use zip::ZipArchive;
use zip::result::ZipError;

use crate::{Falla, Fuente, Res};

/// Lo más que ocupa, ya sin comprimir, un archivo de dentro.
pub(crate) const MAX_PIEZA: u64 = 256 << 20;
/// Lo más que se descomprime de un mismo paquete, sumándolo todo.
const MAX_SUMA: u64 = 1 << 30;
const MAX_PIEZAS: usize = 50_000;

pub(crate) struct Paquete<'a> {
    zip: ZipArchive<&'a mut dyn Fuente>,
    /// Cada archivo por su nombre, y también en minúsculas: hay libros que no se ponen de acuerdo.
    nombres: HashMap<String, usize>,
    /// Los nombres como vienen, en su orden.
    todos: Vec<String>,
    gastado: u64,
}

impl<'a> Paquete<'a> {
    pub(crate) fn abrir(fuente: &'a mut dyn Fuente) -> Res<Self> {
        let zip = ZipArchive::new(fuente).map_err(de_zip)?;
        if zip.len() > MAX_PIEZAS {
            return Err(Falla::Demasiado);
        }
        let todos: Vec<String> = zip
            .file_names()
            .map(|n| n.map(std::borrow::Cow::into_owned).unwrap_or_default())
            .collect();
        let mut nombres = HashMap::new();
        for (i, nombre) in todos.iter().enumerate() {
            nombres.entry(nombre.to_lowercase()).or_insert(i);
        }
        for (i, nombre) in todos.iter().enumerate() {
            nombres.insert(nombre.clone(), i);
        }
        Ok(Self {
            zip,
            nombres,
            todos,
            gastado: 0,
        })
    }

    fn puesto(&self, nombre: &str) -> Option<usize> {
        self.nombres
            .get(nombre)
            .or_else(|| self.nombres.get(&nombre.to_lowercase()))
            .copied()
    }

    pub(crate) fn tiene(&self, nombre: &str) -> bool {
        self.puesto(nombre).is_some()
    }

    pub(crate) fn nombres(&self) -> impl Iterator<Item = &str> {
        self.todos.iter().map(String::as_str)
    }

    /// Un archivo entero. Lo que dice medir no se cree: se cuenta al sacarlo.
    pub(crate) fn leer(&mut self, nombre: &str, tope: u64) -> Res<Vec<u8>> {
        let datos = self.cabeza(nombre, tope + 1)?;
        if datos.len() as u64 > tope {
            return Err(Falla::Demasiado);
        }
        Ok(datos)
    }

    /// Lo primero de un archivo, hasta `cuanto`.
    pub(crate) fn cabeza(&mut self, nombre: &str, cuanto: u64) -> Res<Vec<u8>> {
        let puesto = self.puesto(nombre).ok_or(Falla::Danado)?;
        let queda = MAX_SUMA.checked_sub(self.gastado).ok_or(Falla::Demasiado)?;
        let dentro = self.zip.by_index(puesto).map_err(de_zip)?;
        let mut datos = Vec::new();
        dentro.take(cuanto.min(queda + 1)).read_to_end(&mut datos)?;
        self.gastado += datos.len() as u64;
        if self.gastado > MAX_SUMA {
            return Err(Falla::Demasiado);
        }
        Ok(datos)
    }

    /// Un XML o un XHTML, ya en texto.
    pub(crate) fn texto(&mut self, nombre: &str) -> Res<String> {
        let datos = self.leer(nombre, crate::MAX_TEXTO as u64 * 2)?;
        Ok(crate::texto::descifrar_marcado(&datos))
    }
}

fn de_zip(e: ZipError) -> Falla {
    match e {
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) | ZipError::InvalidPassword => {
            Falla::ConClave
        }
        _ => Falla::Danado,
    }
}

/// Une una ruta de dentro con la carpeta de quien la cita, sin salirse del paquete: «../x» de más se
/// queda en la raíz. Lo de detrás de «#» no cuenta.
pub(crate) fn junto_a(quien: &str, cita: &str) -> String {
    let cita = descodificar(cita.split(['#', '?']).next().unwrap_or_default());
    let mut partes: Vec<&str> = if cita.starts_with('/') {
        Vec::new()
    } else {
        quien.split('/').collect()
    };
    if !cita.starts_with('/') {
        partes.pop();
    }
    for parte in cita.split('/') {
        match parte {
            "" | "." => {}
            ".." => {
                partes.pop();
            }
            parte => partes.push(parte),
        }
    }
    partes.join("/")
}

/// Quita los «%20» de una dirección.
pub(crate) fn descodificar(cita: &str) -> String {
    let b = cita.as_bytes();
    let mut limpio = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hexadecimal = (b[i] == b'%')
            .then(|| cita.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hexadecimal {
            Some(n) => {
                limpio.push(n);
                i += 3;
            }
            None => {
                limpio.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(limpio).unwrap_or_else(|_| cita.to_owned())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn ninguna_cita_se_sale_del_paquete() {
        assert_eq!(
            junto_a("OEBPS/texto/1.xhtml", "../img/a%20b.png#x"),
            "OEBPS/img/a b.png"
        );
        assert_eq!(junto_a("a.xhtml", "../../../etc/passwd"), "etc/passwd");
        assert_eq!(junto_a("x/a.xhtml", "/b.css"), "b.css");
        assert_eq!(junto_a("x/a.xhtml", "%zz%4"), "x/%zz%4");
    }
}
