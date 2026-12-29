//! Bases de datos de Access, `.mdb` y `.accdb`: sus tablas, como las de SQLite. Las consultas, los formularios y las macros,
//! que son programas, ni se miran.

use std::collections::HashMap;
use std::io::Cursor;

use jetdb::data::{RowPosition, TableRows, Value, calculated_column_types, read_table_rows};
use jetdb::{ColumnType, FileError, ObjectType, PageReader, read_catalog, read_table_def};

use crate::datos::Tabla;
use crate::modelo::Hoja;
use crate::ofimatica::corto;
use crate::{Falla, Lectura, Res};

pub(crate) const MAX_ARCHIVO: u64 = 1 << 30;
/// Filas que se enseñan de cada tabla.
const MAX_FILAS: usize = 20_000;
const MAX_TABLAS: usize = 256;
/// Dónde apunta Access qué tablas hay.
const INDICE: &str = "MSysObjects";
const HOJA_DEL_INDICE: u32 = 2;
const MAX_COLUMNAS: usize = 256;
const MAX_CASILLAS: usize = 2_000_000;
const MAX_LETRAS: usize = 32 << 20;
/// De una casilla larga se enseña el principio.
const MAX_CASILLA: usize = 4_000;

pub(crate) fn lo_es(cabeza: &[u8]) -> bool {
    cabeza.starts_with(b"\0\x01\0\0Standard ")
        && cabeza
            .get(13..19)
            .is_some_and(|q| q == b"Jet DB" || q == b"ACE DB")
}

fn falla(e: FileError) -> Falla {
    match e {
        FileError::PasswordRequired | FileError::InvalidPassword => Falla::ConClave,
        _ => Falla::Danado,
    }
}

pub(crate) fn leer(b: Vec<u8>) -> Res<Lectura> {
    let mut base = PageReader::open_reader(Cursor::new(b)).map_err(falla)?;
    let todo = read_catalog(&mut base).map_err(falla)?;
    // Si el índice de las tablas está roto, alguna puede no salir, y no se sabe cuál.
    let indice_roto = read_table_def(&mut base, INDICE, HOJA_DEL_INDICE)
        .and_then(|t| read_table_rows(&mut base, &t))
        .is_ok_and(|r| r.skipped_rows > 0);
    let mut hojas = Vec::new();
    let mut queda = Queda {
        casillas: MAX_CASILLAS,
        letras: MAX_LETRAS,
    };
    let tablas = todo
        .iter()
        .filter(|c| c.object_type == ObjectType::Table && !c.is_system_or_hidden());
    for suya in tablas.take(MAX_TABLAS) {
        // Una tabla estropeada no se lleva a las demás: sale con su nombre, vacía, y se dice.
        let Ok(tabla) = read_table_def(&mut base, &suya.name, suya.table_page) else {
            hojas.push(Hoja {
                nombre: suya.name.clone(),
                tabla: Tabla {
                    faltan: true,
                    ..Tabla::default()
                },
            });
            continue;
        };
        let columnas: Vec<usize> = (0..tabla.columns.len())
            .filter(|i| tabla.columns[*i].is_shown(false))
            .take(MAX_COLUMNAS)
            .collect();
        if columnas.is_empty() {
            continue;
        }
        let calculadas: HashMap<String, ColumnType> = calculated_column_types(&mut base, &tabla);
        let desde = |en| {
            let van = TableRows::new(&tabla, &calculadas).with_columns(&columnas);
            van.starting_at(en)
        };
        let mut van = desde(RowPosition::default());
        let mut dicho = false;
        let sale = juntar(&mut queda, || {
            match van.peek(&mut base) {
                Ok(Some(_)) => {}
                // Las que se ha saltado ella por no poder leerlas se cuentan al final, una vez.
                Ok(None) if van.skipped_rows() > 0 && !dicho => {
                    dicho = true;
                    return Da::Rota;
                }
                Ok(None) => return Da::Fin,
                Err(_) => {
                    // La hoja entera no se lee: se sigue por la siguiente.
                    let page = van.position().page + 1;
                    van = desde(RowPosition { page, row: 0 });
                    return Da::Rota;
                }
            }
            match van.next_row(&mut base) {
                Ok(Some(f)) => Da::Fila(
                    columnas
                        .iter()
                        .map(|i| f.values.get(*i).map(escrito).unwrap_or_default())
                        .collect(),
                ),
                _ => Da::Rota,
            }
        });
        hojas.push(Hoja {
            nombre: tabla.name.clone(),
            tabla: Tabla {
                cabecera: columnas
                    .iter()
                    .map(|i| tabla.columns[*i].name.clone())
                    .collect(),
                filas: sale.filas,
                columnas: columnas.len() as u32,
                recortada: sale.recortada || columnas.len() < tabla.columns.len().min(MAX_COLUMNAS),
                faltan: sale.faltan || indice_roto,
            },
        });
    }
    if hojas.iter().all(|h| h.tabla.columnas == 0) {
        return Err(if hojas.is_empty() && !indice_roto {
            Falla::Vacio
        } else {
            Falla::Danado
        });
    }
    Ok(Lectura::Hojas(hojas))
}

/// Lo que da una tabla cada vez que se le pide.
enum Da {
    Fila(Vec<String>),
    /// Había algo y no se puede leer. Lo de detrás puede que sí.
    Rota,
    Fin,
}

/// Lo que cabe todavía entre todas las tablas.
struct Queda {
    casillas: usize,
    letras: usize,
}

#[derive(Default)]
struct Junto {
    filas: Vec<Vec<String>>,
    recortada: bool,
    faltan: bool,
}

/// Junta las filas de una tabla. Una rota no se lleva a las de detrás, y se dice que falta.
fn juntar(queda: &mut Queda, mut da: impl FnMut() -> Da) -> Junto {
    let mut sale = Junto::default();
    loop {
        match da() {
            Da::Fin => return sale,
            Da::Rota => sale.faltan = true,
            Da::Fila(_)
                if sale.filas.len() >= MAX_FILAS || queda.casillas == 0 || queda.letras == 0 =>
            {
                sale.recortada = true;
                return sale;
            }
            Da::Fila(suya) => {
                queda.casillas = queda.casillas.saturating_sub(suya.len());
                queda.letras = queda
                    .letras
                    .saturating_sub(suya.iter().map(String::len).sum());
                sale.filas.push(suya);
            }
        }
    }
}

fn escrito(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(si) => if *si { t!("Sí") } else { t!("No") }.to_owned(),
        Value::Byte(n) => n.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Long(n) => n.to_string(),
        Value::BigInt(n) => n.to_string(),
        Value::Float(n) => corto(f64::from(*n)),
        Value::Double(n) => corto(*n),
        Value::Text(t) => match t.char_indices().nth(MAX_CASILLA) {
            Some((hasta, _)) => format!("{}…", &t[..hasta]),
            None => t.clone(),
        },
        // Una foto o un documento metidos en una casilla.
        Value::Binary(b) => format!("({})", crate::fichas::peso(b.len() as u64)),
        Value::Money(t) | Value::Numeric(t) => {
            let t = if t.contains('.') {
                t.trim_end_matches('0').trim_end_matches('.')
            } else {
                t
            };
            t.to_owned()
        }
        Value::Timestamp(dias) if jetdb::timestamp::is_date_only(*dias) => {
            jetdb::timestamp::format_timestamp(*dias, "%Y-%m-%d")
        }
        Value::Timestamp(dias) => jetdb::timestamp::format_timestamp(*dias, "%Y-%m-%d %H:%M"),
        Value::Guid(t) | Value::DateTimeExtended(t) => t.clone(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_fila_rota_no_se_lleva_a_las_de_detras_y_se_dice() {
        let junta = |que: Vec<Da>, casillas| {
            let mut que = que.into_iter();
            let mut queda = Queda {
                casillas,
                letras: 100,
            };
            let s = juntar(&mut queda, || que.next().unwrap_or(Da::Fin));
            let filas: Vec<String> = s.filas.concat();
            (filas.join(" "), s.recortada, s.faltan)
        };
        let f = |t: &str| Da::Fila(vec![t.to_owned()]);
        assert_eq!(
            junta(vec![f("a"), f("b")], 9),
            ("a b".to_owned(), false, false)
        );
        let rota = vec![
            f("a"),
            Da::Rota,
            f("b"),
            Da::Rota,
            Da::Rota,
            f("c"),
            Da::Rota,
        ];
        assert_eq!(junta(rota, 9), ("a b c".to_owned(), false, true));
        assert_eq!(junta(vec![Da::Rota], 9), (String::new(), false, true));
        assert_eq!(
            junta(vec![f("a"), f("b"), f("c")], 2),
            ("a b".to_owned(), true, false)
        );
    }

    #[test]
    fn se_conoce_por_como_empieza_y_lo_que_no_lo_es_no_se_cae() {
        assert!(lo_es(b"\0\x01\0\0Standard Jet DB\0\x01"));
        assert!(lo_es(b"\0\x01\0\0Standard ACE DB\0\x02"));
        assert!(!lo_es(b"\0\x01\0\0Standard Otra DB"));
        let mut b = b"\0\x01\0\0Standard Jet DB\0\x01".to_vec();
        for mide in [0, 100, 4096, 40_000] {
            b.resize(b.len().max(mide), 0x41);
            assert!(leer(b.clone()).is_err());
        }
    }
}
