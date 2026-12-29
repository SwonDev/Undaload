//! Un EPUB como lo quieren los Kobo: con cada frase en su propia etiqueta. Sin ellas el lector lo abre con su motor
//! antiguo, que pasa las páginas más despacio y no lleva la cuenta de lo leído. Lo demás del libro no se toca.

use std::io::{Cursor, Write as _};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::epub;
use crate::paquete::{MAX_PIEZA, Paquete};
use crate::{Falla, Fuente, Res};

/// Lo de dentro no es texto que se lea.
const APARTE: [&str; 6] = ["head", "script", "style", "svg", "math", "title"];
/// Con cada una empieza a contar otro párrafo.
const PARRAFOS: [&str; 16] = [
    "p",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "li",
    "blockquote",
    "div",
    "td",
    "th",
    "dt",
    "dd",
    "pre",
    "figcaption",
];

/// Pasa un EPUB a KEPUB.
///
/// # Errors
/// Si no es un EPUB, tiene DRM, está dañado o se ha dejado de seguir.
pub fn para_kobo(fuente: &mut dyn Fuente, seguir: &dyn Fn() -> bool) -> Result<Vec<u8>, Falla> {
    let mut p = Paquete::abrir(fuente)?;
    if !epub::es(&mut p) {
        return Err(Falla::NoEs);
    }
    epub::sin_drm(&mut p)?;
    let opf = epub::donde_esta_el_opf(&mut p)?;
    let paginas = epub::paginas(&opf, &p.texto(&opf)?);
    let mut nombres: Vec<String> = p.nombres().map(str::to_owned).collect();
    nombres.retain(|n| !n.is_empty() && !n.ends_with('/') && n != "mimetype");
    let mut z = ZipWriter::new(Cursor::new(Vec::new()));
    let mut poner = |nombre: &str, datos: &[u8], como| -> Res<()> {
        let opciones = SimpleFileOptions::default()
            .compression_method(como)
            .last_modified_time(zip::DateTime::default());
        z.start_file(nombre, opciones).map_err(|_| Falla::Danado)?;
        z.write_all(datos).map_err(|_| Falla::Demasiado)
    };
    poner(
        "mimetype",
        b"application/epub+zip",
        CompressionMethod::Stored,
    )?;
    for nombre in nombres {
        if !seguir() {
            return Err(Falla::Demasiado);
        }
        if paginas.contains(&nombre.to_lowercase()) {
            let marcado = p.texto(&nombre)?;
            poner(
                &nombre,
                con_frases(&marcado).as_bytes(),
                CompressionMethod::Deflated,
            )?;
        } else {
            let datos = p.leer(&nombre, MAX_PIEZA)?;
            poner(&nombre, &datos, CompressionMethod::Deflated)?;
        }
    }
    Ok(z.finish().map_err(|_| Falla::Demasiado)?.into_inner())
}

/// Una etiqueta: cómo se llama y si abre, cierra o las dos cosas.
struct Etiqueta<'a> {
    nombre: &'a str,
    cierra: bool,
    sola: bool,
}

impl<'a> Etiqueta<'a> {
    fn de(cruda: &'a str) -> Option<Self> {
        let dentro = cruda.strip_prefix('<')?.strip_suffix('>')?;
        let (cierra, dentro) = match dentro.strip_prefix('/') {
            Some(d) => (true, d),
            None => (false, dentro),
        };
        let fin = dentro
            .find(|c: char| c.is_whitespace() || c == '/')
            .unwrap_or(dentro.len());
        let nombre = &dentro[..fin];
        nombre
            .starts_with(|c: char| c.is_ascii_alphabetic())
            .then_some(Self {
                nombre,
                cierra,
                sola: dentro.ends_with('/'),
            })
    }

    fn es(&self, cual: &str) -> bool {
        self.nombre.eq_ignore_ascii_case(cual)
    }
}

/// Dónde acaba lo que empieza con `<`. Un «mayor que» dentro de unas comillas no cuenta.
fn fin_de(marcado: &str, desde: usize) -> usize {
    let resto = &marcado[desde..];
    for (abre, cierra) in [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")] {
        if resto.starts_with(abre) {
            return resto
                .find(cierra)
                .map_or(marcado.len(), |n| desde + n + cierra.len());
        }
    }
    let mut comilla = None;
    for (i, b) in resto.bytes().enumerate() {
        match (comilla, b) {
            (None, b'>') => return desde + i + 1,
            (None, b'"' | b'\'') => comilla = Some(b),
            (Some(c), b) if c == b => comilla = None,
            _ => {}
        }
    }
    marcado.len()
}

fn con_frases(marcado: &str) -> String {
    let mut sale = String::with_capacity(marcado.len() * 3 / 2);
    // Cuántas de las que no se leen hay abiertas.
    let mut aparte = 0_usize;
    let mut en_cuerpo = false;
    let (mut parrafo, mut frase) = (0_usize, 0_usize);
    let mut i = 0;
    while i < marcado.len() {
        if !marcado[i..].starts_with('<') {
            let fin = marcado[i..].find('<').map_or(marcado.len(), |n| i + n);
            let texto = &marcado[i..fin];
            if en_cuerpo && aparte == 0 && !texto.trim().is_empty() {
                for f in frases(texto) {
                    if f.trim().is_empty() {
                        sale.push_str(f);
                        continue;
                    }
                    frase += 1;
                    sale.push_str(&format!(
                        "<span class=\"koboSpan\" id=\"kobo.{}.{frase}\">{f}</span>",
                        parrafo.max(1)
                    ));
                }
            } else {
                sale.push_str(texto);
            }
            i = fin;
            continue;
        }
        let fin = fin_de(marcado, i);
        let cruda = &marcado[i..fin];
        i = fin;
        let Some(e) = Etiqueta::de(cruda) else {
            sale.push_str(cruda);
            continue;
        };
        if APARTE.iter().any(|a| e.es(a)) {
            match (e.cierra, e.sola) {
                (true, _) => aparte = aparte.saturating_sub(1),
                (false, false) => aparte += 1,
                (false, true) => {}
            }
        }
        if aparte > 0 {
            sale.push_str(cruda);
        } else if e.es("body") && !e.cierra {
            en_cuerpo = true;
            sale.push_str(cruda);
            if !e.sola {
                sale.push_str("<div id=\"book-columns\"><div id=\"book-inner\">");
            }
        } else if e.es("body") {
            en_cuerpo = false;
            sale.push_str("</div></div>");
            sale.push_str(cruda);
        } else if e.es("img") && en_cuerpo && !e.cierra && e.sola {
            parrafo += 1;
            frase = 1;
            sale.push_str(&format!(
                "<span class=\"koboSpan\" id=\"kobo.{parrafo}.1\">{cruda}</span>"
            ));
        } else {
            if !e.cierra && PARRAFOS.iter().any(|p| e.es(p)) {
                parrafo += 1;
                frase = 0;
            }
            sale.push_str(cruda);
        }
    }
    sale
}

/// Un texto en frases, cada una con el espacio que la sigue. Una entidad («&amp;») no se parte.
fn frases(texto: &str) -> Vec<&str> {
    let mut hay = Vec::new();
    let mut desde = 0;
    let mut acaba = false;
    let mut hueco = false;
    for (i, c) in texto.char_indices() {
        if hueco && !c.is_whitespace() {
            hay.push(&texto[desde..i]);
            desde = i;
            (acaba, hueco) = (false, false);
        }
        match c {
            '.' | '?' | '!' | '…' => acaba = true,
            '»' | '”' | '’' | '"' | '\'' | ')' | ']' if acaba => {}
            c if c.is_whitespace() => hueco = acaba,
            _ => acaba = false,
        }
    }
    if desde < texto.len() {
        hay.push(&texto[desde..]);
    }
    hay
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cada_frase_lleva_la_suya_y_lo_demas_queda_igual() {
        let de = "<html><head><title>No. Esto no.</title></head><body class=\"a>b\"><!-- ni. esto -->\
                  <p>Uno. «¿Dos?» <i>Tres</i> &amp; más.</p>\n<p><img src=\"x.png\"/></p>\
                  <svg><text>Tampoco. No.</text></svg></body></html>";
        let a = con_frases(de);
        assert_eq!(
            a,
            "<html><head><title>No. Esto no.</title></head><body class=\"a>b\"><div id=\"book-columns\">\
             <div id=\"book-inner\"><!-- ni. esto --><p><span class=\"koboSpan\" id=\"kobo.1.1\">Uno. </span>\
             <span class=\"koboSpan\" id=\"kobo.1.2\">«¿Dos?» </span><i><span class=\"koboSpan\" id=\"kobo.1.3\">\
             Tres</span></i><span class=\"koboSpan\" id=\"kobo.1.4\"> &amp; más.</span></p>\n<p>\
             <span class=\"koboSpan\" id=\"kobo.3.1\"><img src=\"x.png\"/></span></p>\
             <svg><text>Tampoco. No.</text></svg></div></div></body></html>"
        );
    }

    #[test]
    fn uno_mal_hecho_no_para_ni_pierde_nada() {
        for roto in [
            "<",
            "<p",
            "a<b",
            "<!-- sin fin",
            "<p a=\"",
            "</body>",
            "",
            "<body/>",
        ] {
            let sale = con_frases(roto);
            let limpio = sale
                .replace("</div></div>", "")
                .replace("<div id=\"book-columns\"><div id=\"book-inner\">", "");
            assert_eq!(limpio, roto);
        }
    }
}
