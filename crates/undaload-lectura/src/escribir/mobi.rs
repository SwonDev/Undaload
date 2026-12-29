//! Un MOBI de los de siempre (KF7): es lo que abre cualquier Kindle por cable, del primero al último. Los nuevos
//! también lo leen; un EPUB copiado por cable, ninguno.
//!
//! El formato no tiene norma publicada: está descrito en la wiki de MobileRead. Lo que se escribe aquí se vuelve a
//! leer con [`crate::mobi`] en las pruebas.

use std::cell::RefCell;
use std::collections::HashMap;

use super::{Escriba, Habla, Material, las_que_salen, limpio, numero_de, senalados, sigue};
use crate::modelo::{Destino, Enlace, Libro, Sitio, una_linea};
use crate::{Falla, Res};

const NADA: u32 = u32::MAX;
/// Lo que lleva cada trozo de texto. Los sitios se cuentan en múltiplos de esto: no puede ser otro.
const TROZO: usize = 4096;
/// De 1904 a 1970, que es desde cuándo cuenta Palm.
const DE_PALM: u64 = 2_082_844_800;
/// Lo que ocupa la cabecera de MOBI, sin los dieciséis primeros bytes.
const CABECERA: usize = 232;
const UTF8: u32 = 65001;
/// Las cifras de una dirección.
const CIFRAS: usize = 10;

pub(super) fn escribir(libro: &Libro, con: &mut Material<'_>) -> Res<Vec<u8>> {
    let titulo = libro
        .titulo
        .as_deref()
        .map(una_linea)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Sin título".to_owned());
    let mut fotos: Vec<Vec<u8>> = Vec::new();
    let mut imagenes: HashMap<u32, String> = HashMap::new();
    let mut portada = None;
    for n in las_que_salen(libro) {
        sigue(con)?;
        let Some(bytes) = (con.imagen)(n) else {
            continue;
        };
        if !super::Envase::Mobi.admite(&bytes) {
            continue;
        }
        if libro.portada == Some(n) {
            portada = Some(fotos.len() as u32);
        }
        fotos.push(bytes);
        imagenes.insert(n, format!("recindex=\"{:05}\"", fotos.len()));
    }
    let texto = marcado(libro, &imagenes, con)?;

    let mut trozos: Vec<Vec<u8>> = vec![Vec::new()];
    for desde in (0..texto.len()).step_by(TROZO) {
        sigue(con)?;
        let hasta = (desde + TROZO).min(texto.len());
        let mut suyo = comprimir(&texto[desde..hasta]);
        // Una letra que se queda a medias va entera en este, y detrás se dice cuánto sobra.
        let sobra = texto[hasta..]
            .iter()
            .take_while(|b| *b & 0xc0 == 0x80)
            .count();
        suyo.extend_from_slice(&texto[hasta..hasta + sobra]);
        suyo.push(sobra as u8);
        trozos.push(suyo);
    }
    let de_texto = trozos.len() - 1;
    let tras_el_texto = trozos.len() as u32;
    let primera_foto = if fotos.is_empty() {
        NADA
    } else {
        tras_el_texto
    };
    trozos.extend(fotos);
    let flis = trozos.len() as u32;
    trozos.push(flis_de());
    trozos.push(fcis_de(texto.len() as u32));
    trozos.push(b"\xe9\x8e\r\n".to_vec());
    trozos[0] = cabecera(&Datos {
        libro,
        titulo: &titulo,
        largo: texto.len() as u32,
        de_texto,
        tras_el_texto,
        primera_foto,
        portada,
        flis,
    })?;
    if trozos.len() > usize::from(u16::MAX) {
        return Err(Falla::Demasiado);
    }
    envolver(&titulo, &trozos, con.ahora)
}

/// Todo el libro en una sola página, con cada enlace apuntando al byte en el que empieza lo suyo.
fn marcado(libro: &Libro, imagenes: &HashMap<u32, String>, con: &Material<'_>) -> Res<Vec<u8>> {
    let senalados = senalados(libro);
    // Hasta que no está todo escrito no se sabe en qué byte cae cada cosa: mientras, el número de la que se pide,
    // que ocupa lo mismo.
    let pedidos: RefCell<Vec<Sitio>> = RefCell::default();
    let pendiente = |s: Sitio| {
        let mut suyos = pedidos.borrow_mut();
        suyos.push(s);
        format!("filepos=@{:09}", suyos.len() - 1)
    };
    let hay = |s: Sitio| (s.capitulo as usize) < libro.capitulos.len();
    let enlace = |e: &Enlace| match &e.destino {
        Destino::Articulo { .. } => None,
        Destino::Dentro(s) => hay(*s).then(|| format!("<a {}>", pendiente(*s))),
        Destino::Fuera(url) => ["http://", "https://", "mailto:"]
            .iter()
            .any(|v| url.starts_with(v))
            .then(|| format!("<a href=\"{}\">", limpio(url))),
    };
    let mut escriba = Escriba::nuevo(Habla::Kindle, &senalados, imagenes, &enlace);
    let indice: Vec<_> = libro.indice.iter().filter(|p| hay(p.sitio)).collect();
    let del_indice = Sitio {
        capitulo: u32::MAX,
        ..Sitio::default()
    };
    let mut sale = String::from("<html><head><guide>");
    if !indice.is_empty() {
        sale.push_str(&format!(
            "<reference type=\"toc\" title=\"{}\" {} />",
            t!("Índice"),
            pendiente(del_indice)
        ));
    }
    sale.push_str(&format!(
        "<reference type=\"text\" title=\"Principio\" {} /></guide></head><body>",
        pendiente(libro.comienzo)
    ));
    let cabeza = sale.len();
    for (c, capitulo) in (0_u32..).zip(&libro.capitulos) {
        sigue(con)?;
        if c > 0 {
            sale.push_str("<mbp:pagebreak/>\n");
        }
        for (b, bloque) in (0_u32..).zip(&capitulo.bloques) {
            escriba.bloque(&mut sale, c, b, bloque);
        }
        escriba.acabar_lista(&mut sale);
    }
    // El índice va al final: abrir el libro por una lista de capítulos no es empezar a leer.
    let fin = sale.len();
    if !indice.is_empty() {
        sale.push_str("<mbp:pagebreak/>\n<h2>Índice</h2>\n");
        for p in indice {
            sale.push_str(&format!(
                "<p width=\"{}em\"><a {}>{}</a></p>\n",
                p.nivel,
                pendiente(p.sitio),
                limpio(&una_linea(&p.titulo))
            ));
        }
    }
    sale.push_str("</body></html>");
    let mut bytes = sale.into_bytes();
    if bytes.len() > u32::MAX as usize {
        return Err(Falla::Demasiado);
    }
    let pedidos = pedidos.borrow();
    let donde = |s: Sitio| {
        if s == del_indice {
            fin
        } else {
            let suyo = escriba.donde.get(&(s.capitulo, s.bloque));
            suyo.copied().unwrap_or(cabeza)
        }
    };
    let citas: Vec<usize> = memchr::memmem::find_iter(&bytes, b"filepos=@").collect();
    for i in citas {
        // Lo que pone el libro lleva sus «<» escapados: detrás de una etiqueta abierta solo está lo que se ha escrito
        // aquí.
        if i > cabeza && !bytes[..i].ends_with(b"<a ") {
            continue;
        }
        let desde = i + "filepos=".len();
        let Some(suyo) = bytes
            .get(desde + 1..desde + CIFRAS)
            .and_then(|n| std::str::from_utf8(n).ok()?.parse::<usize>().ok())
            .and_then(|n| pedidos.get(n))
        else {
            continue;
        };
        let dicho = format!("{:0CIFRAS$}", donde(*suyo));
        bytes[desde..desde + CIFRAS].copy_from_slice(dicho.as_bytes());
    }
    Ok(bytes)
}

/// La compresión de PalmDOC: lo que ya ha salido hace poco se cita, y un espacio con su letra ocupa un byte.
fn comprimir(b: &[u8]) -> Vec<u8> {
    const LEJOS: usize = 2047;
    const LARGO: usize = 10;
    let mut sale = Vec::with_capacity(b.len());
    // Dónde se vio por última vez cada trío de letras.
    let mut vistos: HashMap<[u8; 3], usize> = HashMap::new();
    let mut i = 0;
    let apuntar = |vistos: &mut HashMap<[u8; 3], usize>, i: usize| {
        if let Some(t) = b.get(i..i + 3) {
            vistos.insert([t[0], t[1], t[2]], i);
        }
    };
    while i < b.len() {
        let antes = b
            .get(i..i + 3)
            .and_then(|t| vistos.get(&[t[0], t[1], t[2]]))
            .copied()
            .filter(|d| i - d <= LEJOS);
        if let Some(d) = antes {
            let largo = (0..LARGO.min(b.len() - i))
                .take_while(|n| b[d + n] == b[i + n])
                .count();
            if largo >= 3 {
                let par = 0x8000 | ((i - d) << 3) | (largo - 3);
                sale.extend_from_slice(&(par as u16).to_be_bytes());
                for n in 0..largo {
                    apuntar(&mut vistos, i + n);
                }
                i += largo;
                continue;
            }
        }
        apuntar(&mut vistos, i);
        match b[i] {
            b' ' if b.get(i + 1).is_some_and(|x| (0x40..0x80).contains(x)) => {
                sale.push(b[i + 1] ^ 0x80);
                apuntar(&mut vistos, i + 1);
                i += 2;
            }
            0 | 9..=0x7f => {
                sale.push(b[i]);
                i += 1;
            }
            _ => {
                // Los demás bytes van en tandas de ocho, precedidos de cuántos son.
                let tanda = b[i..]
                    .iter()
                    .take(8)
                    .take_while(|x| !matches!(x, 0 | 9..=0x7f))
                    .count();
                sale.push(tanda as u8);
                sale.extend_from_slice(&b[i..i + tanda]);
                for n in 1..tanda {
                    apuntar(&mut vistos, i + n);
                }
                i += tanda;
            }
        }
    }
    sale
}

struct Datos<'a> {
    libro: &'a Libro,
    titulo: &'a str,
    largo: u32,
    de_texto: usize,
    tras_el_texto: u32,
    primera_foto: u32,
    portada: Option<u32>,
    flis: u32,
}

fn cabecera(d: &Datos<'_>) -> Res<Vec<u8>> {
    let numero = numero_de(d.libro);
    let suyo = u32::from_str_radix(&numero[..8], 16).unwrap_or(1);
    let fichas = fichas(d, &numero);
    let titulo = d.titulo.as_bytes();
    let desde_titulo = 16 + CABECERA + fichas.len();
    let mut b = vec![0_u8; 16 + CABECERA];
    let mut corto = |i: usize, n: u16| b[i..i + 2].copy_from_slice(&n.to_be_bytes());
    // Comprimido como PalmDOC, y sin cifrar.
    corto(0, 2);
    corto(8, u16::try_from(d.de_texto).map_err(|_| Falla::Demasiado)?);
    corto(10, TROZO as u16);
    corto(192, 1);
    corto(
        194,
        u16::try_from(d.flis.saturating_sub(1)).map_err(|_| Falla::Demasiado)?,
    );
    // Cada trozo de texto lleva detrás lo que le sobra a la última letra.
    corto(242, 1);
    let mut poner = |i: usize, n: u32| b[i..i + 4].copy_from_slice(&n.to_be_bytes());
    poner(4, d.largo);
    poner(20, CABECERA as u32);
    poner(24, 2);
    poner(28, UTF8);
    poner(32, suyo);
    poner(36, 6);
    for i in (40..80).step_by(4) {
        poner(i, NADA);
    }
    poner(80, d.tras_el_texto);
    poner(84, desde_titulo as u32);
    poner(88, titulo.len() as u32);
    poner(92, lengua(d.libro.idioma.as_deref()));
    poner(104, 6);
    poner(108, d.primera_foto);
    // Con fichas detrás.
    poner(128, 0x50);
    poner(164, NADA);
    poner(168, NADA);
    poner(196, 1);
    poner(200, d.flis + 1);
    poner(204, 1);
    poner(208, d.flis);
    poner(212, 1);
    poner(224, NADA);
    poner(232, NADA);
    poner(236, NADA);
    poner(244, NADA);
    b[16..20].copy_from_slice(b"MOBI");
    b.extend_from_slice(&fichas);
    b.extend_from_slice(titulo);
    // El Kindle le escribe cosas detrás del nombre: necesita sitio, y acabar en múltiplo de cuatro.
    let hasta = (b.len() + 2048).next_multiple_of(4);
    b.resize(hasta, 0);
    Ok(b)
}

/// Los datos sueltos: título, autor, portada…
fn fichas(d: &Datos<'_>, numero: &str) -> Vec<u8> {
    let mut hay: Vec<(u32, Vec<u8>)> = Vec::new();
    for a in &d.libro.autores {
        hay.push((100, una_linea(a).into_bytes()));
    }
    let sueltos = [
        (101, &d.libro.editorial),
        (103, &d.libro.resumen),
        (106, &d.libro.fecha),
        (524, &d.libro.idioma),
    ];
    for (tipo, dicho) in sueltos {
        if let Some(dicho) = dicho.as_deref().filter(|t| !t.trim().is_empty()) {
            hay.push((tipo, una_linea(dicho).into_bytes()));
        }
    }
    hay.push((503, d.titulo.as_bytes().to_vec()));
    // Con esto sale entre los libros, y no entre los documentos, y con su portada.
    hay.push((501, b"EBOK".to_vec()));
    hay.push((113, numero.as_bytes().to_vec()));
    if let Some(n) = d.portada {
        hay.push((201, n.to_be_bytes().to_vec()));
        hay.push((202, n.to_be_bytes().to_vec()));
        hay.push((203, 0_u32.to_be_bytes().to_vec()));
    }
    let mut dentro = Vec::new();
    for (tipo, dicho) in &hay {
        dentro.extend_from_slice(&tipo.to_be_bytes());
        dentro.extend_from_slice(&(dicho.len() as u32 + 8).to_be_bytes());
        dentro.extend_from_slice(dicho);
    }
    let mut b = b"EXTH".to_vec();
    b.extend_from_slice(&(dentro.len() as u32 + 12).to_be_bytes());
    b.extend_from_slice(&(hay.len() as u32).to_be_bytes());
    b.extend_from_slice(&dentro);
    // El relleno no cuenta en lo que dice medir.
    let hasta = b.len().next_multiple_of(4);
    b.resize(hasta, 0);
    b
}

/// El idioma con los números de Windows: con él elige el Kindle el diccionario.
fn lengua(idioma: Option<&str>) -> u32 {
    let suyo = idioma.unwrap_or_default().to_ascii_lowercase();
    match suyo.split(['-', '_']).next().unwrap_or_default() {
        "es" => 0x0a,
        "en" => 0x09,
        "fr" => 0x0c,
        "de" => 0x07,
        "it" => 0x10,
        "pt" => 0x16,
        "ca" => 0x03,
        "nl" => 0x13,
        "ru" => 0x19,
        "ja" => 0x11,
        "zh" => 0x04,
        _ => 0,
    }
}

/// Dos trozos fijos que buscan los Kindle antiguos.
fn flis_de() -> Vec<u8> {
    let mut b = b"FLIS".to_vec();
    b.extend_from_slice(&[0, 0, 0, 8, 0, 0x41, 0, 0, 0, 0, 0, 0]);
    b.extend_from_slice(&NADA.to_be_bytes());
    b.extend_from_slice(&[0, 1, 0, 3, 0, 0, 0, 3, 0, 0, 0, 1]);
    b.extend_from_slice(&NADA.to_be_bytes());
    b
}

fn fcis_de(largo: u32) -> Vec<u8> {
    let mut b = b"FCIS".to_vec();
    b.extend_from_slice(&[0, 0, 0, 0x14, 0, 0, 0, 0x10, 0, 0, 0, 1, 0, 0, 0, 0]);
    b.extend_from_slice(&largo.to_be_bytes());
    b.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0x20, 0, 0, 0, 8]);
    b.extend_from_slice(&[0, 1, 0, 1, 0, 0, 0, 0]);
    b
}

/// Los trozos en una base de datos de Palm.
fn envolver(titulo: &str, trozos: &[Vec<u8>], ahora: i64) -> Res<Vec<u8>> {
    let cuando = u32::try_from(u64::try_from(ahora).unwrap_or(0) + DE_PALM).unwrap_or(0);
    let mut nombre: Vec<u8> = titulo
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c as u8
            } else {
                b'_'
            }
        })
        .take(31)
        .collect();
    nombre.resize(32, 0);
    let mut b = nombre;
    b.extend_from_slice(&[0; 4]);
    b.extend_from_slice(&cuando.to_be_bytes());
    b.extend_from_slice(&cuando.to_be_bytes());
    b.extend_from_slice(&[0; 16]);
    b.extend_from_slice(b"BOOKMOBI");
    b.extend_from_slice(&(trozos.len() as u32 * 2 + 1).to_be_bytes());
    b.extend_from_slice(&[0; 4]);
    b.extend_from_slice(&(trozos.len() as u16).to_be_bytes());
    let mut va = b.len() + trozos.len() * 8 + 2;
    for (i, t) in (0_u32..).zip(trozos) {
        let donde = u32::try_from(va).map_err(|_| Falla::Demasiado)?;
        b.extend_from_slice(&donde.to_be_bytes());
        b.extend_from_slice(&(i * 2).to_be_bytes());
        va += t.len();
    }
    b.extend_from_slice(&[0; 2]);
    for t in trozos {
        b.extend_from_slice(t);
    }
    Ok(b)
}
