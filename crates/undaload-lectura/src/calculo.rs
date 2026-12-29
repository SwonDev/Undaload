//! Hojas de cálculo que no son XML: el XLS de siempre y el XLSB. Se leen los valores ya calculados; las fórmulas y
//! las macros ni se miran.

use std::io::{Read, Seek};

use calamine::{Data, Range, Reader, Xls, XlsError, Xlsb, XlsbError};

use crate::datos::Tabla;
use crate::modelo::Hoja;
use crate::ofimatica::{MAX_CASILLAS, MAX_COLUMNAS, MAX_FILAS, MAX_HOJAS, corto, fecha};
use crate::{Falla, Lectura, Res};

pub(crate) fn xls(fuente: impl Read + Seek) -> Res<Lectura> {
    let libro = Xls::new(fuente).map_err(|e| match e {
        XlsError::Password => Falla::ConClave,
        _ => Falla::Danado,
    })?;
    hojas(libro)
}

pub(crate) fn xlsb(fuente: impl Read + Seek) -> Res<Lectura> {
    let libro = Xlsb::new(fuente).map_err(|e| match e {
        XlsbError::Password => Falla::ConClave,
        _ => Falla::Danado,
    })?;
    hojas(libro)
}

fn hojas<R: Read + Seek, L: Reader<R>>(mut libro: L) -> Res<Lectura> {
    let mut salen = Vec::new();
    let mut casillas = 0;
    for nombre in libro.sheet_names().into_iter().take(MAX_HOJAS) {
        // Una hoja que solo es un gráfico no tiene casillas.
        let Ok(rango) = libro.worksheet_range(&nombre) else {
            continue;
        };
        let tabla = tabla(&rango, &mut casillas);
        if !tabla.filas.is_empty() || !tabla.cabecera.is_empty() {
            salen.push(Hoja { nombre, tabla });
        }
    }
    if salen.is_empty() {
        return Err(Falla::Vacio);
    }
    Ok(Lectura::Hojas(salen))
}

fn tabla(rango: &Range<Data>, casillas: &mut usize) -> Tabla {
    let (alto, ancho) = rango.get_size();
    let mut recortada = ancho > MAX_COLUMNAS;
    let mut filas = Vec::new();
    for fila in rango.rows() {
        if filas.len() >= MAX_FILAS || *casillas >= MAX_CASILLAS {
            recortada |= filas.len() < alto;
            break;
        }
        let mut suya: Vec<String> = fila.iter().take(MAX_COLUMNAS).map(escrito).collect();
        while suya.last().is_some_and(String::is_empty) {
            suya.pop();
        }
        *casillas += suya.len();
        filas.push(suya);
    }
    while filas.last().is_some_and(Vec::is_empty) {
        filas.pop();
    }
    Tabla::de_filas(filas, recortada)
}

fn escrito(dato: &Data) -> String {
    match dato {
        Data::Int(n) => n.to_string(),
        Data::Float(n) => corto(*n),
        Data::String(t) | Data::DateTimeIso(t) | Data::DurationIso(t) => t.clone(),
        Data::Bool(si) => if *si { "VERDADERO" } else { "FALSO" }.to_owned(),
        // Ya viene contado desde 1900, sea cual sea el año en que empieza el libro.
        Data::DateTime(d) if d.is_datetime() => {
            fecha(d.as_f64(), false).unwrap_or_else(|| corto(d.as_f64()))
        }
        Data::DateTime(d) => duracion(d.as_f64()),
        Data::Error(e) => e.to_string(),
        Data::Empty => String::new(),
    }
}

/// Horas, minutos y segundos de una parte de un día.
fn duracion(dias: f64) -> String {
    let segundos = (dias * 86_400.0).round();
    if !segundos.is_finite() || !(0.0..1e12).contains(&segundos) {
        return corto(dias);
    }
    let s = segundos as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}
