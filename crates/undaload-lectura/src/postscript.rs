//! PostScript y EPS, que no son dibujos sino programas que los hacen. Aquí se ejecutan con un intérprete en Rust y sale
//! un PDF. El programa no toca el disco, ni las letras del Mac, ni nada de fuera, y si no acaba, se corta.

use std::time::{Duration, Instant};

use crate::Falla;
use crate::rareza::Mapa;

/// Lo que se le deja trabajar. Un dibujo tarda menos de un segundo; un programa puede no acabar nunca.
const PLAZO: Duration = Duration::from_secs(12);
/// Lo que puede pedir de memoria.
const MEMORIA: usize = 384 << 20;
/// Un EPS con sus fotos dentro.
pub const MAX_ARCHIVO: u64 = 256 << 20;
/// Con cuántos puntos por pulgada se cuenta lo que no son trazos.
const PUNTOS: f64 = 300.0;
/// El envoltorio de los EPS de Windows: delante dice dónde está el programa y dónde la vista previa.
const ENVUELTO: [u8; 4] = [0xC5, 0xD0, 0xD3, 0xC6];

/// Lo que un programa de Windows manda delante y detrás para que la impresora cambie de idioma.
const DE_IMPRESORA: &[u8] = b"\x1b%-12345X";

/// ¿Es un documento o un dibujo PostScript? Una letra también empieza así, y un LaTeX puede parecerlo.
#[must_use]
pub fn lo_es(cabeza: &[u8]) -> bool {
    if cabeza.starts_with(&ENVUELTO) {
        return true;
    }
    let Some(c) = sin_impresora(cabeza).strip_prefix(b"%!") else {
        return false;
    };
    let empieza = |que: &[u8]| {
        let c = c.trim_ascii_start();
        c.get(..que.len())
            .is_some_and(|c| c.eq_ignore_ascii_case(que))
    };
    let recurso = empieza(b"PS-Adobe-3.0 Resource-") && !empieza(b"PS-Adobe-3.0 Resource-Form");
    let otra_cosa = [&b"PS-AdobeFont"[..], b"FontType", b"TeX", b"BIB"];
    !recurso && !otra_cosa.iter().any(|o| empieza(o))
}

/// Sin lo que va dirigido a la impresora y no es del programa.
fn sin_impresora(b: &[u8]) -> &[u8] {
    if !b.starts_with(DE_IMPRESORA) {
        // Las hay que ponen esto delante para empezar de cero.
        return b.strip_prefix(b"\x04").unwrap_or(b);
    }
    let cerca = &b[..b.len().min(4096)];
    let desde = cerca.windows(2).position(|v| v == b"%!").unwrap_or(0);
    let b = &b[desde..];
    let hasta = b
        .windows(DE_IMPRESORA.len())
        .rposition(|v| v == DE_IMPRESORA);
    &b[..hasta.filter(|h| *h > 0).unwrap_or(b.len())]
}

/// El dibujo o el documento, ya en PDF.
///
/// # Errors
/// Si el programa falla antes de acabar su primera página, no pinta nada o, con [`Falla::Demasiado`], no acaba.
pub fn a_pdf(b: &[u8]) -> Result<Vec<u8>, Falla> {
    con_plazo(b, PLAZO)
}

fn con_plazo(b: &[u8], plazo: Duration) -> Result<Vec<u8>, Falla> {
    // Vale para todo el proceso: desde aquí ningún documento llega a un archivo ni a una letra de este Mac.
    stet::deny_host_access();
    let acaba = Instant::now() + plazo;
    let b = programa(b).ok_or(Falla::Danado)?;
    let primero = ejecutar(b, false, acaba)?;
    // El que se rompe a medias o no suelta la hoja deja lo que llevara pintado, si había pintado algo.
    let pdf = if primero.queda_algo {
        ejecutar(&[b, b"\nshowpage\n"].concat(), true, acaba)?.pdf
    } else {
        primero.pdf
    };
    let pdf = pdf.ok_or(Falla::Danado)?;
    if pdf.is_empty() {
        Err(Falla::Vacio)
    } else {
        Ok(pdf)
    }
}

struct Hecho {
    /// Nada, si el programa falló.
    pdf: Option<Vec<u8>>,
    /// Hay hojas o trazos que no han llegado al PDF.
    queda_algo: bool,
}

fn ejecutar(b: &[u8], a_medias: bool, acaba: Instant) -> Result<Hecho, Falla> {
    let mut suyo = stet::Interpreter::builder().safer().suppress_output();
    if a_medias {
        suyo = suyo.keep_partial_pages();
    }
    let mut suyo = suyo.build();
    let c = suyo.context();
    c.max_local_vm = MEMORIA;
    c.set_timeout(Some(acaba.saturating_duration_since(Instant::now())));
    let pdf = suyo.render_to_pdf(b, PUNTOS).ok();
    // Lo pintado de uno que no acaba no se enseña: podría ser cualquier cosa a medias.
    if Instant::now() >= acaba {
        return Err(Falla::Demasiado);
    }
    let hojas = pdf.is_none() && suyo.context().page_count > 0;
    Ok(Hecho {
        queda_algo: hojas || !suyo.warnings().is_empty(),
        pdf,
    })
}

/// Lo que se ejecuta: el archivo sin lo de la impresora o, en los EPS de Windows, lo que va dentro del envoltorio.
fn programa(b: &[u8]) -> Option<&[u8]> {
    if !b.starts_with(&ENVUELTO) {
        return Some(sin_impresora(b));
    }
    let (desde, mide) = (numero(b, 4)?, numero(b, 8)?);
    b.get(desde..desde.checked_add(mide)?)
}

fn numero(b: &[u8], i: usize) -> Option<usize> {
    let t = b.get(i..i + 4)?;
    Some(u32::from_le_bytes([t[0], t[1], t[2], t[3]]) as usize)
}

/// La vista previa que dejó dentro el programa que lo hizo, como una imagen.
#[must_use]
pub fn previa(b: &[u8]) -> Option<Vec<u8>> {
    if b.starts_with(&ENVUELTO) {
        let (desde, mide) = (numero(b, 20)?, numero(b, 24)?);
        let tiff = b.get(desde..desde.checked_add(mide)?)?;
        return (tiff.starts_with(b"II") || tiff.starts_with(b"MM")).then(|| tiff.to_vec());
    }
    en_letras(b)
}

/// La de los EPS de Unix va escrita en hexadecimal entre los comentarios, de arriba abajo y con el blanco a cero.
fn en_letras(b: &[u8]) -> Option<Vec<u8>> {
    const MARCA: &[u8] = b"%%BeginPreview:";
    let donde = b
        .windows(MARCA.len())
        .take(1 << 20)
        .position(|v| v == MARCA)?;
    let t = &b[donde + MARCA.len()..];
    let linea = t.split(|c| matches!(c, b'\r' | b'\n')).next()?;
    let mut n = std::str::from_utf8(linea).ok()?.split_whitespace();
    let mut n = || n.next()?.parse::<usize>().ok();
    let (ancho, alto, bits) = (n()?, n()?, n()?);
    if !matches!(bits, 1 | 2 | 4 | 8)
        || !(32..=4096).contains(&ancho)
        || !(32..=4096).contains(&alto)
    {
        return None;
    }
    let fila = (ancho * bits).div_ceil(8);
    let mut letras = t[linea.len()..]
        .iter()
        .take_while(|c| **c != b'E')
        .filter_map(|c| char::from(*c).to_digit(16))
        .chain(std::iter::repeat(0));
    let mut m = Mapa::nuevo(ancho, alto).ok()?;
    let tope = (1_usize << bits) - 1;
    for suya in m.puntos.chunks_exact_mut(ancho * 4) {
        let datos: Vec<u8> = (0..fila)
            .map(|_| (letras.next().unwrap_or(0) << 4 | letras.next().unwrap_or(0)) as u8)
            .collect();
        for (x, p) in suya.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let en = x * bits;
            let v = usize::from(datos[en / 8]) >> (8 - bits - en % 8) & tope;
            let gris = 255 - (v * 255 / tope) as u8;
            *p = [gris, gris, gris, 255];
        }
    }
    Some(m.en_tiff())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const UN_RATO: Duration = Duration::from_secs(2);

    fn dibuja(programa: &str) -> Result<Vec<u8>, Falla> {
        con_plazo(format!("%!PS\n{programa}").as_bytes(), UN_RATO)
    }

    #[test]
    fn un_dibujo_sale_en_pdf_a_su_medida() {
        let eps = b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 240 160\n%%EndComments\n10 10 50 50 rectfill\nshowpage\n";
        assert!(lo_es(eps));
        let pdf = a_pdf(eps).expect("se dibuja");
        assert!(pdf.starts_with(b"%PDF-"));
        let pdf = String::from_utf8_lossy(&pdf).replace(".0", "");
        assert!(pdf.contains("[0 0 240 160]"), "no mide lo suyo");
        assert_eq!(dibuja("1 1 add pop"), Err(Falla::Vacio));
        assert_eq!(dibuja("esto no es nada"), Err(Falla::Danado));
        // Lo pintado se queda aunque luego falle, no suelte la hoja o vaya en el envoltorio de Windows.
        for sale in ["9 9 9 9 rectfill esto no es nada", "9 9 9 9 rectfill"] {
            // Con el plazo de verdad: el corto es para los que no acaban, y con el Mac ocupado no les daba tiempo.
            assert_eq!(a_pdf(format!("%!PS\n{sale}").as_bytes()).map(drop), Ok(()));
        }
        let mut de_windows = ENVUELTO.to_vec();
        de_windows.extend(30_u32.to_le_bytes());
        de_windows.extend((eps.len() as u32 - 9).to_le_bytes());
        de_windows.extend([0; 18]);
        de_windows.extend(&eps[..eps.len() - 9]);
        assert!(a_pdf(&de_windows).is_ok());
    }

    #[test]
    fn el_que_no_acaba_se_corta() {
        let empieza = Instant::now();
        assert_eq!(dibuja("{ } loop"), Err(Falla::Demasiado));
        assert!(empieza.elapsed() < UN_RATO * 3, "{:?}", empieza.elapsed());
        // El que se llama a sí mismo y el que lo pide todo.
        assert!(dibuja("/f { f 1 pop } def f showpage").is_err());
        assert!(dibuja("/a [] def { /a [ a 60000 array ] def } loop").is_err());
        assert!(dibuja("true setglobal /a [] def { /a [ a 60000 array ] def } loop").is_err());
    }

    #[test]
    fn lo_que_era_para_la_impresora_no_estorba() {
        let suelto = a_pdf(b"%!PS\n9 9 9 9 rectfill showpage\n").expect("se dibuja");
        let mandado = b"\x1b%-12345X@PJL ENTER LANGUAGE=POSTSCRIPT\r\n%!PS\n9 9 9 9 rectfill showpage\n\x04\x1b%-12345X";
        // Con una hoja en blanco de más, no medirían lo mismo.
        assert_eq!(a_pdf(mandado).expect("se dibuja").len(), suelto.len());
    }

    /// Ni leer, ni escribir, ni borrar, ni lanzar nada.
    #[test]
    fn no_llega_a_ningun_archivo() {
        let suyo = std::env::temp_dir().join(format!("undaload-ps-{}", std::process::id()));
        std::fs::write(&suyo, "0 0 9 9 rectfill").expect("temporal");
        let otro = suyo.with_extension("otro");
        let (ruta, otra) = (suyo.display(), otro.display());
        for orden in [
            format!("({ruta}) (r) file pop"),
            format!("(%os%{ruta}) (r) file pop"),
            format!("({ruta}) run"),
            format!("({otra}) (w) file (hola) writestring"),
            format!("({ruta}) deletefile"),
            format!("({ruta}) ({otra}) renamefile"),
            "(%pipe%/usr/bin/true) (r) file pop".to_owned(),
        ] {
            // Solo pinta si se lo han dejado hacer.
            let hecho = dibuja(&format!(
                "{{ {orden} }} stopped not {{ 9 9 9 9 rectfill showpage }} if"
            ));
            assert_eq!(hecho, Err(Falla::Vacio), "{orden}");
        }
        assert!(suyo.exists() && !otro.exists());
        std::fs::remove_file(suyo).expect("temporal");
    }

    #[test]
    fn se_conoce_por_como_empieza() {
        for si in [
            &b"%!PS-Adobe-3.0\n"[..],
            b"%!\n",
            b"\x04%!PS\n",
            b"\xc5\xd0\xd3\xc6",
            b"%!OPS-1.0 %%Creator",
            b"%!PS-Adobe-3.0 Resource-Form\n",
            b"\x1b%-12345X@PJL JOB\r\n@PJL ENTER LANGUAGE=POSTSCRIPT\r\n%!PS-Adobe-3.0\r\n",
        ] {
            assert!(lo_es(si), "{si:?}");
        }
        for no in [
            &b"%!PS-AdobeFont-1.0: Faro"[..],
            b"%!FontType1",
            b"%!PS-Adobe-3.0 Resource-CMap\n",
            b"%!TEX root = libro.tex\n",
            b"%! TeX program = lualatex\n",
            b"\x1b%-12345X@PJL ENTER LANGUAGE=PCL\r\n",
            b"%PDF-1.4",
            b"",
        ] {
            assert!(!lo_es(no), "{no:?}");
        }
    }

    #[test]
    fn la_vista_previa_de_dentro_sale_del_derecho() {
        let filas = "%FF000000\n".to_owned() + &"%00000000\n".repeat(31);
        let eps =
            format!("%!PS-Adobe-3.0 EPSF-3.0\n%%BeginPreview: 32 32 1 32\n{filas}%%EndPreview\n");
        let tiff = previa(eps.as_bytes()).expect("la lleva");
        let puntos = &tiff[tiff.len() - 32 * 32 * 4..];
        // Uno es negro, y la primera fila es la de arriba.
        assert_eq!((puntos[0], puntos[8 * 4], puntos[32 * 4]), (0, 255, 255));
        let mut de_windows = ENVUELTO.to_vec();
        de_windows.extend([0; 16]);
        de_windows.extend(30_u32.to_le_bytes());
        de_windows.extend(4_u32.to_le_bytes());
        de_windows.extend(b"\xff\xffII*\0");
        assert_eq!(previa(&de_windows).as_deref(), Some(&b"II*\0"[..]));
        // La que dice estar donde no hay nada.
        de_windows[24..28].fill(0xFF);
        assert_eq!(previa(&de_windows), None);
        assert_eq!(previa(b"%!PS\n%%BeginPreview: 9999999 9999999 8 1\n"), None);
    }
}
