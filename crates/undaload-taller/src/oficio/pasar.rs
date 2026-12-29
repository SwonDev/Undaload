//! Pasar un libro a otro formato. Se escribe aquí, encerrado: dentro van sus imágenes, que son de fuera.

use std::fs::File;
use std::io::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

use undaload_lectura::Lectura;
use undaload_lectura::escribir::{self, DeUnPdf, Envase, Material, Suelto};
use undaload_lectura::{Bloque, Libro, Recurso};

use super::{Paro, lectura};
use crate::mensajes::{DatosPdf, Fallo, PaginaPdf};
use crate::parrafos;

/// El lado mayor de una portada o de una imagen que hay que volver a escribir: el doble de una pantalla de tinta.
pub(super) const LADO: f64 = 2400.0;
/// Letras con las que se averigua en qué idioma está.
const PARA_EL_IDIOMA: usize = 60_000;

fn ahora() -> i64 {
    let desde = SystemTime::now().duration_since(UNIX_EPOCH);
    desde.map_or(0, |d| d.as_secs() as i64)
}

fn hacer(
    libro: &Libro,
    en: Envase,
    paro: &Paro,
    imagen: &dyn Fn(u32) -> Option<Vec<u8>>,
) -> Result<Vec<u8>, Fallo> {
    let mut con = Material {
        imagen: &mut |n| imagen(n),
        seguir: &|| paro.seguir().is_ok(),
        ahora: ahora(),
    };
    escribir::escribir(libro, en, &mut con)
        .map_err(|f| paro.seguir().err().unwrap_or_else(|| lectura::en_claro(f)))
}

/// Un libro ya leído. Una hoja de cálculo o una ficha no lo son.
pub(super) fn de_un_libro(
    leido: &Lectura,
    en: Envase,
    paro: &Paro,
    imagen: &dyn Fn(u32) -> Option<Vec<u8>>,
) -> Result<Vec<u8>, Fallo> {
    let Lectura::Libro(libro) = leido else {
        return Err(Fallo::Desconocido);
    };
    hacer(libro, en, paro, imagen)
}

/// Un PDF, por lo que pone en sus páginas. Sus dibujos se quedan en él: solo pasa la primera, de portada.
pub(super) fn de_un_pdf(
    cuantas: u32,
    datos: DatosPdf,
    portada: Option<Vec<u8>>,
    en: Envase,
    paro: &Paro,
    pagina: &dyn Fn(u32) -> Result<PaginaPdf, Fallo>,
) -> Result<Vec<u8>, Fallo> {
    // Quien lo hizo no deja sacar su texto: eso no se salta.
    if !datos.se_copia {
        return Err(Fallo::ConDrm);
    }
    let mut paginas = Vec::new();
    let mut muestra = String::new();
    for n in 0..cuantas {
        paro.seguir()?;
        // De una página rota se pierde esa, y no el libro.
        let suya = match pagina(n) {
            Ok(p) => p,
            Err(e @ (Fallo::Cancelado | Fallo::ConClave | Fallo::ConDrm)) => return Err(e),
            Err(_) => PaginaPdf::default(),
        };
        if muestra.len() < PARA_EL_IDIOMA {
            muestra.push_str(&suya.texto);
            muestra.push(' ');
        }
        paginas.push(
            parrafos::trozos(&suya)
                .into_iter()
                .map(|t| Suelto {
                    dice: t.dice,
                    titulo: t.titulo,
                })
                .collect(),
        );
    }
    let indice = datos.indice.into_iter();
    let datos = DeUnPdf {
        titulo: datos.titulo,
        autor: datos.autor,
        idioma: parrafos::lengua(&muestra).map(str::to_owned),
        indice: indice
            .filter_map(|p| Some((p.titulo, p.nivel, p.ir?.pagina)))
            .collect(),
    };
    let mut libro = escribir::de_paginas(paginas, datos).ok_or(Fallo::Vacio)?;
    if portada.is_some() {
        libro.portada = Some(0);
        libro.recursos.push(Recurso {
            nombre: "portada".to_owned(),
            medida: None,
        });
    }
    debug_assert!(
        libro
            .capitulos
            .iter()
            .flat_map(|c| &c.bloques)
            .all(|b| !matches!(b, Bloque::Imagen { .. }))
    );
    hacer(&libro, en, paro, &|_| portada.clone())
}

pub(super) fn escribir(bytes: &[u8], mut destino: &File) -> Result<(), Fallo> {
    destino.write_all(bytes).map_err(|_| Fallo::NoSeGuarda)?;
    destino.sync_all().map_err(|_| Fallo::NoSeGuarda)
}
