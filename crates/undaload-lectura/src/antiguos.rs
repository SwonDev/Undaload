//! Los procesadores de textos sencillos de los noventa: Write, el que venía con Windows 3, y Microsoft Works. De ellos se
//! lee el texto con sus párrafos.

use std::io::Seek;

use cfb::CompoundFile;
use encoding_rs::WINDOWS_1252;

use crate::modelo::{Alinea, Clase, Libro};
use crate::obra::Obra;
use crate::{Falla, Res, ole, texto};

/// Lo más que ocupa uno: son de cuando un disco entero cabía en esto.
pub(crate) const MAX_ARCHIVO: u64 = 64 << 20;

fn largo(b: &[u8], en: usize) -> Option<usize> {
    Some(u32::from_le_bytes(*b.get(en..)?.first_chunk()?) as usize)
}

fn corto(b: &[u8], en: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(
        *b.get(en..)?.first_chunk()?,
    )))
}

/// Un documento con ese texto: un párrafo por renglón, y un salto de página donde lo haya.
fn con_su_texto(formato: &str, dicho: &str) -> Res<Libro> {
    let mut libro = Libro {
        formato: formato.to_owned(),
        ..Libro::default()
    };
    let mut obra = Obra::default();
    for parrafo in dicho.split(['\r', '\n']) {
        for (i, hoja) in parrafo.split('\u{c}').enumerate() {
            obra.cortar();
            obra.como(Clase::Normal, Alinea::Suya);
            if i > 0 {
                obra.salto_de_pagina();
            }
            for (j, linea) in hoja.split('\u{b}').enumerate() {
                if j > 0 {
                    obra.linea();
                }
                // Lo demás que no se escribe eran sus propias marcas: el número de la página, un dibujo.
                let limpio: String = linea
                    .chars()
                    .filter(|c| *c == '\t' || !c.is_control())
                    .collect();
                obra.escribir(&limpio, 0, false);
            }
        }
    }
    libro
        .reparos
        .push("se lee sin sus letras ni sus imágenes".to_owned());
    texto::un_capitulo(&mut libro, obra)?;
    Ok(libro)
}

// ------------------------------------------------------------------------------------------------ Write

const PAGINA: usize = 128;

/// Un `.wri`. Word para MS-DOS empieza igual, y se distingue porque no dice cuántas páginas ocupa.
pub(crate) fn es_write(cabeza: &[u8]) -> bool {
    matches!(
        cabeza.first_chunk::<6>(),
        Some([0x31 | 0x32, 0xbe, 0, 0, 0, 0xab])
    )
}

pub(crate) fn write(b: &[u8]) -> Res<Libro> {
    let fin = largo(b, 14)
        .filter(|f| (PAGINA..=b.len()).contains(f))
        .ok_or(Falla::Danado)?;
    // Los dibujos van entre el texto, tal cual: hay que saber qué trozos lo son para no leerlos.
    let mut dibujos: Vec<(usize, usize)> = Vec::new();
    let desde = corto(b, 18).unwrap_or(0) * PAGINA;
    let hasta = corto(b, 20).unwrap_or(0) * PAGINA;
    for hoja in b
        .get(desde..hasta.min(b.len()))
        .unwrap_or_default()
        .as_chunks::<PAGINA>()
        .0
    {
        let mut empieza = largo(hoja, 0).unwrap_or(0);
        for i in 0..usize::from(hoja[PAGINA - 1]).min(20) {
            let (Some(acaba), Some(suyo)) = (largo(hoja, 4 + i * 6), corto(hoja, 8 + i * 6)) else {
                break;
            };
            // Cuántos bytes dice, y en el diecisiete, si es un dibujo.
            let dice = hoja.get(4 + suyo).copied().unwrap_or(0);
            let es_dibujo = suyo != 0xffff
                && dice >= 17
                && hoja.get(4 + suyo + 17).is_some_and(|b| b & 0x10 != 0);
            if es_dibujo {
                dibujos.push((empieza, acaba));
            }
            empieza = acaba;
        }
    }
    let mut dicho = String::new();
    let mut va = PAGINA;
    for (de, a) in dibujos.into_iter().chain([(fin, fin)]) {
        if de >= va && de <= fin {
            dicho += &WINDOWS_1252.decode_without_bom_handling(&b[va..de]).0;
        }
        va = va.max(a.min(fin));
    }
    con_su_texto(t!("Documento de Write"), &dicho.replace("\r\n", "\n"))
}

// ------------------------------------------------------------------------------------------------ Works

const DE_4: &str = "/MN0";
const DE_8: &str = "/CONTENTS";

pub(crate) fn es_works<F: std::io::Read + Seek>(partes: &mut CompoundFile<F>) -> bool {
    partes.exists(DE_4) && partes.exists("/MM")
        || partes.exists(DE_8) && ole::parte(partes, DE_8).is_some_and(|b| es_por_trozos(&b))
}

pub(crate) fn works<F: std::io::Read + Seek>(partes: &mut CompoundFile<F>) -> Res<Libro> {
    let dicho = if let Some(b) = ole::parte(partes, DE_8).filter(|b| es_por_trozos(b)) {
        del_ocho(&b)?
    } else {
        del_cuatro(&ole::parte(partes, DE_4).ok_or(Falla::Danado)?)?
    };
    con_su_texto(t!("Documento de Microsoft Works"), &dicho)
}

/// El de Works 5 a 9, y el de Works 2000, que se llama a sí mismo de otra manera.
fn es_por_trozos(b: &[u8]) -> bool {
    b.starts_with(b"CHNKWKS") || b.starts_with(b"CHNKINK")
}

/// Works 3 y 4: la cabecera dice dónde empieza y acaba el texto.
fn del_cuatro(b: &[u8]) -> Res<String> {
    let suyo = largo(b, 0x22)
        .zip(largo(b, 0x26))
        .and_then(|(de, a)| b.get(de..a));
    let suyo = suyo
        .filter(|_| b.get(1) == Some(&0xfe))
        .ok_or(Falla::Danado)?;
    Ok(WINDOWS_1252
        .decode_without_bom_handling(suyo)
        .0
        .into_owned())
}

/// Works 5 a 9: un índice de trozos, y el texto es el que se llama así, en UTF-16.
fn del_ocho(b: &[u8]) -> Res<String> {
    let mut indice = 0x18;
    let mut dicho = String::new();
    // El índice puede ir en varios trozos; ninguno lleva a uno de antes.
    while let Some(aqui) = b.get(indice..) {
        let Some(cuantos) = corto(aqui, 2) else { break };
        let sigue = largo(aqui, 4).unwrap_or(0);
        let mut va = 8;
        for _ in 0..cuantos.min(1000) {
            let Some(suyo) = aqui.get(va..) else { break };
            let mide = corto(suyo, 0).unwrap_or(0);
            if mide < 24 {
                break;
            }
            if suyo.get(2..6) == Some(b"TEXT") {
                let (de, n) = (largo(suyo, 16).unwrap_or(0), largo(suyo, 20).unwrap_or(0));
                let trozo = b
                    .get(de..de.saturating_add(n).min(b.len()))
                    .unwrap_or_default();
                dicho += &encoding_rs::UTF_16LE.decode_without_bom_handling(trozo).0;
            }
            va += mide;
        }
        if sigue <= indice {
            break;
        }
        indice = sigue;
    }
    if dicho.is_empty() {
        Err(Falla::Vacio)
    } else {
        Ok(dicho)
    }
}

#[cfg(test)]
mod pruebas {
    use std::io::{Cursor, Write as _};

    use super::*;
    use crate::modelo::Bloque;
    use crate::{Lectura, leer};

    fn parrafos(b: &[u8], nombre: &str) -> Res<Vec<String>> {
        let Lectura::Libro(l) = leer(&mut Cursor::new(b), nombre)? else {
            panic!("no es un libro")
        };
        let suyos = l.capitulos.iter().flat_map(|c| &c.bloques);
        Ok(suyos
            .map(|b| match b {
                Bloque::Parrafo(p) => p.texto.clone(),
                otro => panic!("{otro:?}"),
            })
            .collect())
    }

    /// Con un dibujo entre dos párrafos.
    fn un_write() -> Vec<u8> {
        let trozos: [&[u8]; 3] = [
            b"Ma\xf1ana hay pleamar\r\n",
            b"\x01\x02DIBUJO\x03",
            b"Y luego, bajamar\r\n",
        ];
        let fin = PAGINA + trozos.iter().map(|t| t.len()).sum::<usize>();
        let hoja = fin.div_ceil(PAGINA);
        let mut b = vec![0x31, 0xbe, 0, 0, 0, 0xab];
        b.resize(PAGINA, 0);
        b[14..18].copy_from_slice(&(fin as u32).to_le_bytes());
        b[18..20].copy_from_slice(&(hoja as u16).to_le_bytes());
        b[20..22].copy_from_slice(&(hoja as u16 + 1).to_le_bytes());
        b.extend(trozos.concat());
        b.resize((hoja + 1) * PAGINA, 0);
        let p = &mut b[hoja * PAGINA..];
        p[..4].copy_from_slice(&(PAGINA as u32).to_le_bytes());
        let mut va = PAGINA;
        for (i, t) in trozos.iter().enumerate() {
            va += t.len();
            p[4 + i * 6..8 + i * 6].copy_from_slice(&(va as u32).to_le_bytes());
            let suyo: u16 = if i == 1 { 60 } else { 0xffff };
            p[8 + i * 6..10 + i * 6].copy_from_slice(&suyo.to_le_bytes());
        }
        p[64] = 17;
        p[64 + 17] = 0x10;
        p[PAGINA - 1] = 3;
        b
    }

    fn un_works(partes: &[(&str, &[u8])]) -> Vec<u8> {
        let mut c = CompoundFile::create(Cursor::new(Vec::new())).expect("crea");
        for (ruta, b) in partes {
            c.create_stream(ruta)
                .expect("parte")
                .write_all(b)
                .expect("escribe");
        }
        c.flush().expect("cierra");
        c.into_inner().into_inner()
    }

    fn del_ocho_de(marca: &[u8], sigue: u32) -> Vec<u8> {
        let texto: Vec<u8> = "Mañana\rhay pleamar\r"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let mut b = marca.to_vec();
        b.resize(0x18, 0);
        b.extend([0xf8, 1, 1, 0]);
        b.extend(sigue.to_le_bytes());
        b.extend([0x18, 0]);
        b.extend(b"TEXT\0\0\x01\0\0\0TEXT");
        b.extend(0x100_u32.to_le_bytes());
        b.extend((texto.len() as u32).to_le_bytes());
        b.resize(0x100, 0);
        b.extend(texto);
        b
    }

    #[test]
    fn de_write_y_de_works_sale_su_texto() {
        let dos = [
            "Mañana hay pleamar".to_owned(),
            "Y luego, bajamar".to_owned(),
        ];
        assert_eq!(parrafos(&un_write(), "a.wri"), Ok(dos.to_vec()));
        for marca in [&b"CHNKWKS"[..], b"CHNKINK"] {
            let b = un_works(&[(DE_8, &del_ocho_de(marca, u32::MAX))]);
            let dos = ["Mañana".to_owned(), "hay pleamar".to_owned()];
            assert_eq!(parrafos(&b, "a.wps"), Ok(dos.to_vec()));
        }
        let mut viejo = vec![6, 0xfe];
        viejo.resize(0x100, 0);
        viejo[0x22..0x26].copy_from_slice(&0x100_u32.to_le_bytes());
        viejo[0x26..0x2a].copy_from_slice(&0x107_u32.to_le_bytes());
        viejo.extend(b"Bajamar y lo que no es texto");
        let b = un_works(&[(DE_4, &viejo), ("/MM", b"ND")]);
        assert_eq!(parrafos(&b, "a.wps"), Ok(vec!["Bajamar".to_owned()]));
    }

    #[test]
    fn los_cortados_y_los_que_dan_vueltas_se_paran() {
        let b = un_write();
        for corte in 6..b.len() {
            let _ = parrafos(&b[..corte], "a.wri");
        }
        let mut raro = b;
        raro[14..18].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(parrafos(&raro, "a.wri"), Err(Falla::Danado));
        // El índice que sigue es él mismo, o uno de antes.
        for sigue in [0, 0x18] {
            let b = un_works(&[(DE_8, &del_ocho_de(b"CHNKWKS", sigue))]);
            assert_eq!(parrafos(&b, "a.wps").map(|p| p.len()), Ok(2));
        }
        let vacio = un_works(&[(DE_8, b"CHNKWKS"), ("/MM", b"")]);
        assert_eq!(parrafos(&vacio, "a.wps"), Err(Falla::Vacio));
        // Otra cosa que tenga una parte con ese nombre no es de Works.
        assert_eq!(
            parrafos(&un_works(&[(DE_8, b"otra cosa")]), "a.wps"),
            Err(Falla::NoEs)
        );
    }
}
