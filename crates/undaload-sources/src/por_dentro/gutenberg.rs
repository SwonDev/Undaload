//! Proyecto Gutenberg: la ficha del libro, su portada, cómo empieza y su índice.
//!
//! La ficha es su RDF, que publica para programas. El índice sale de los enlaces que el propio libro lleva delante; si solo
//! son números, los títulos se buscan en el libro entero.

use super::{Parte, PorDentro, Que, llano, sin_gritar};
use crate::explorar::Escrito;

const CASA: &str = "https://www.gutenberg.org/cache/epub/";
/// Capítulos que se enseñan como mucho.
const CAPITULOS: usize = 400;
/// Letras del comienzo.
const COMIENZO: usize = 6_000;

/// Dónde está su ficha.
#[must_use]
pub fn ruta_de_ficha(id: u64) -> String {
    format!("{CASA}{id}/pg{id}.rdf")
}

/// Dónde está el libro en una página.
#[must_use]
pub fn ruta_del_libro(id: u64) -> String {
    format!("{CASA}{id}/pg{id}-images.html")
}

/// Su portada.
#[must_use]
pub fn portada(id: u64) -> String {
    format!("{CASA}{id}/pg{id}.cover.medium.jpg")
}

/// Lee su ficha.
#[must_use]
pub fn leer_ficha(rdf: &str) -> PorDentro {
    let mut p = PorDentro::default();
    let uno = |etiqueta: &str| dentro_de(rdf, etiqueta).next();
    if let Some(resumen) = uno("pgterms:marc520") {
        const AVISO: &str = "(This is an automatically generated summary.)";
        let resumen = crate::texto::desescapar(resumen);
        p.resumen_de_programa = resumen.contains(AVISO);
        let resumen = llano(&resumen.replace(AVISO, ""), 2_000);
        p.textos
            .push((Que::DeQueVa, Escrito::de_markdown(&resumen)));
    }
    p.al_mes = uno("pgterms:downloads").and_then(|n| n.trim().parse().ok());
    p.licencia = uno("dcterms:rights")
        .map(|t| llano(t, 160))
        .filter(|t| !t.is_empty());
    if let Some(autor) = uno("dcterms:creator") {
        let suyo = |que: &str| dentro_de(autor, que).next().map(|t| llano(t, 120));
        if let Some(nombre) = suyo("pgterms:name") {
            let nombre = del_derecho(&nombre);
            let vida = match (suyo("pgterms:birthdate"), suyo("pgterms:deathdate")) {
                (Some(nace), Some(muere)) => format!(", {nace}-{muere}"),
                _ => String::new(),
            };
            p.datos.push(("Autor", format!("{nombre}{vida}")));
        }
    }
    if let Some(quien) = uno("pgterms:marc508") {
        let quien = llano(quien, 200);
        let quien = quien
            .strip_prefix("Produced by ")
            .unwrap_or(&quien)
            .trim_end_matches('.');
        p.datos.push(("Preparado por", quien.to_owned()));
    }
    for de in ["dcterms:subject", "pgterms:bookshelf"] {
        for tema in dentro_de(rdf, de) {
            let Some(valor) = dentro_de(tema, "rdf:value").next() else {
                continue;
            };
            let valor = llano(valor, 60);
            // «PQ» es su sitio en una biblioteca, y «Spain -- Social life -- Fiction», tres temas.
            for t in valor.split(" -- ") {
                let t = t.strip_prefix("Category: ").unwrap_or(t).trim();
                if t.chars().count() > 3
                    && !p.etiquetas.iter().any(|e| e == t)
                    && p.etiquetas.len() < 10
                {
                    p.etiquetas.push(t.to_owned());
                }
            }
        }
    }
    p
}

/// «Pérez Galdós, Benito» se lee «Benito Pérez Galdós».
fn del_derecho(nombre: &str) -> String {
    match nombre.split_once(", ") {
        Some((apellidos, resto)) if !resto.contains(',') => format!("{resto} {apellidos}"),
        _ => nombre.to_owned(),
    }
}

/// Lo que hay dentro de cada `<etiqueta …>…</etiqueta>`.
fn dentro_de<'a>(xml: &'a str, etiqueta: &str) -> impl Iterator<Item = &'a str> {
    let (abre, cierra) = (format!("<{etiqueta}"), format!("</{etiqueta}>"));
    let mut resto = xml;
    std::iter::from_fn(move || {
        loop {
            resto = &resto[resto.find(&abre)? + abre.len()..];
            // Que no sea otra que empieza igual.
            if !resto.starts_with(['>', ' ', '\n', '\t', '/']) {
                continue;
            }
            let fin = resto.find('>')?;
            if resto[..fin].ends_with('/') {
                resto = &resto[fin + 1..];
                continue;
            }
            let hasta = fin + 1 + resto[fin + 1..].find(&cierra)?;
            let suyo = &resto[fin + 1..hasta];
            resto = &resto[hasta..];
            return Some(suyo);
        }
    })
}

/// Un enlace del índice: a qué sitio del libro va y qué pone.
struct Entrada<'a> {
    ancla: &'a str,
    dice: String,
}

/// Lo que sale del principio del libro.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Principio {
    /// Cómo empieza, con sus párrafos separados por un renglón en blanco.
    pub comienzo: String,
    pub indice: Vec<Parte>,
    /// El índice solo tiene números: los títulos están en el resto del libro.
    pub solo_numeros: bool,
}

/// Lee el principio de un libro, o el libro entero: con él, un índice de números encuentra sus títulos.
#[must_use]
pub fn leer_libro(html: &str) -> Principio {
    let libro = sin_el_marco(html);
    let entradas = entradas(libro);
    let numeros = entradas.iter().filter(|e| es_numero(&e.dice)).count();
    let solo_numeros = numeros * 2 > entradas.len();
    let titulos: Vec<String> = entradas
        .iter()
        .map(|e| {
            if es_numero(&e.dice) {
                titulo_en(libro, e.ancla).unwrap_or_else(|| sin_adornos(&e.dice))
            } else {
                sin_adornos(&e.dice)
            }
        })
        .collect();
    let faltan = titulos.iter().filter(|t| es_numero(t)).count();
    Principio {
        comienzo: comienzo(libro),
        indice: en_partes(titulos),
        solo_numeros: solo_numeros && faltan * 2 > numeros,
    }
}

/// El libro sin los avisos de la casa, que van delante y detrás.
fn sin_el_marco(html: &str) -> &str {
    let desde = html
        .find("*** START OF")
        .and_then(|i| Some(i + html[i..].find("</")?))
        .unwrap_or(0);
    let hasta = html[desde..]
        .find("*** END OF")
        .map_or(html.len(), |i| desde + i);
    &html[desde..hasta]
}

/// Los enlaces del índice: los primeros que van seguidos dentro del propio libro. Las notas y las páginas también enlazan, y
/// no son capítulos.
fn entradas(libro: &str) -> Vec<Entrada<'_>> {
    /// Lo que puede haber entre un enlace del índice y el siguiente.
    const CERCA: usize = 900;
    let mut suyas: Vec<Entrada<'_>> = Vec::new();
    let mut fin_del_ultimo = 0;
    let mut desde = 0;
    while let Some(i) = libro[desde..].find("<a ") {
        let abre = desde + i;
        let Some(cierra) = libro[abre..].find('>').map(|f| abre + f) else {
            break;
        };
        desde = cierra + 1;
        let etiqueta = &libro[abre..cierra];
        let Some(ancla) = etiqueta
            .split_once("href=\"#")
            .and_then(|(_, r)| r.split('"').next())
        else {
            continue;
        };
        let Some(hasta) = libro[desde..].find("</a>").map(|f| desde + f) else {
            break;
        };
        let dice = llano(&libro[desde..hasta], 200);
        desde = hasta;
        let de_adorno = dice.is_empty()
            || ancla.starts_with("Footnote")
            || ancla.starts_with("FNanchor")
            || ancla.starts_with("Page")
            || ancla.starts_with("page")
            // «23», «[4]»: una página o una nota. Los capítulos van en romanos o con su título.
            || dice.chars().all(|c| c.is_ascii_digit() || "[]().,".contains(c));
        if de_adorno {
            continue;
        }
        if !suyas.is_empty() && abre - fin_del_ultimo > CERCA {
            // Ya ha empezado el libro.
            if suyas.len() > 2 {
                break;
            }
            suyas.clear();
        }
        if !suyas.iter().any(|e| e.ancla == ancla) {
            suyas.push(Entrada { ancla, dice });
        }
        fin_del_ultimo = hasta;
        if suyas.len() >= CAPITULOS {
            break;
        }
    }
    if suyas.len() > 2 { suyas } else { Vec::new() }
}

/// ¿Es solo el número de un capítulo? «-IV-», «Chapter: I.,», «Capítulo 3».
fn es_numero(dice: &str) -> bool {
    let sin_nombre = |p: &str| {
        ![
            "capítulo",
            "capitulo",
            "chapter",
            "chap",
            "cap",
            "chapitre",
            "kapitel",
        ]
        .contains(&p.to_lowercase().as_str())
    };
    let palabras: Vec<&str> = dice
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .filter(|p| sin_nombre(p))
        .collect();
    !palabras.is_empty() && palabras.len() <= 2 && palabras.iter().all(|p| es_cifra(p))
}

fn es_cifra(palabra: &str) -> bool {
    palabra.chars().all(|c| c.is_ascii_digit())
        || palabra.chars().all(|c| "IVXLCivxlc".contains(c)) && palabra.len() < 9
}

/// Sin las rayas ni los puntos que rodean a un número o a un título.
fn sin_adornos(dice: &str) -> String {
    dice.trim_matches(|c: char| c.is_whitespace() || "-–—.,:;*_".contains(c))
        .to_owned()
}

/// El título que hay en ese sitio del libro: el primer encabezado que diga algo más que su número.
fn titulo_en(libro: &str, ancla: &str) -> Option<String> {
    const CERCA: usize = 1_500;
    let sitio = [format!("id=\"{ancla}\""), format!("name=\"{ancla}\"")]
        .iter()
        .find_map(|a| libro.find(a.as_str()))?;
    // El ancla puede ir dentro de su encabezado.
    let desde = libro[..sitio]
        .rfind("<h")
        .filter(|h| sitio - h < 200 && !libro[*h..sitio].contains("</h"))
        .unwrap_or(sitio);
    let trozo = &libro[desde..libro.floor_char_boundary(desde + CERCA)];
    let mut resto = trozo;
    for _ in 0..3 {
        let i = resto.find("<h")?;
        let abre = i + resto[i..].find('>')? + 1;
        let cierra = abre + resto[abre..].find("</h")?;
        let dice = llano(&resto[abre..cierra], 160);
        resto = &resto[cierra + 3..];
        let titulo = sin_su_numero(&dice);
        if !titulo.is_empty() && !es_numero(&titulo) {
            return Some(titulo);
        }
    }
    None
}

/// «-IV-La familia de piedra» es «La familia de piedra».
fn sin_su_numero(dice: &str) -> String {
    let limpio = sin_adornos(dice);
    let numero: String = limpio.chars().take_while(|c| c.is_alphanumeric()).collect();
    let resto = &limpio[numero.len()..];
    // Detrás del número tiene que haber una raya o un punto: si no, es la primera palabra.
    if es_cifra(&numero)
        && !numero.is_empty()
        && resto.trim_start().starts_with(['-', '–', '—', '.', ':'])
    {
        sin_adornos(resto)
    } else {
        limpio
    }
}

/// Los capítulos, cada uno en su parte.
fn en_partes(titulos: Vec<String>) -> Vec<Parte> {
    const PARTES: [&str; 12] = [
        "parte", "part", "partie", "libro", "book", "livre", "tomo", "volume", "acto", "act",
        "jornada", "teil",
    ];
    let es_parte = |t: &str| {
        let t = t.to_lowercase();
        let mut palabras = t.split_whitespace();
        let (una, dos) = (palabras.next(), palabras.next());
        let vale = |p: Option<&str>| {
            p.is_some_and(|p| PARTES.contains(&p.trim_matches(|c: char| !c.is_alphanumeric())))
        };
        t.chars().count() < 40 && (vale(una) || vale(dos))
    };
    let mut partes: Vec<Parte> = Vec::new();
    for t in titulos {
        if es_parte(&t) {
            partes.push(Parte {
                titulo: sin_gritar(&t),
                capitulos: Vec::new(),
            });
        } else {
            match partes.last_mut() {
                Some(p) => p.capitulos.push(t),
                None => partes.push(Parte {
                    titulo: String::new(),
                    capitulos: vec![t],
                }),
            }
        }
    }
    partes
}

/// Los primeros párrafos de verdad: ni la portada, ni el índice, ni quién lo ha preparado.
fn comienzo(libro: &str) -> String {
    /// Un párrafo más corto que esto, antes de empezar, es de la portada.
    const DE_VERDAD: usize = 220;
    let mut salida = String::new();
    let mut resto = libro;
    while let Some(i) = resto.find("<p") {
        resto = &resto[i + 2..];
        if !resto.starts_with(['>', ' ']) {
            continue;
        }
        let (Some(abre), Some(cierra)) = (resto.find('>'), resto.find("</p>")) else {
            break;
        };
        if abre >= cierra {
            continue;
        }
        let trozo = &resto[abre + 1..cierra];
        resto = &resto[cierra..];
        let de_indice = trozo.matches("href=\"#").count() > 1;
        let p = llano(trozo, 3_000);
        if p.is_empty() || de_indice || salida.is_empty() && p.chars().count() < DE_VERDAD {
            continue;
        }
        if !salida.is_empty() {
            salida.push_str("\n\n");
        }
        salida.push_str(&p);
        if salida.chars().count() >= COMIENZO {
            break;
        }
    }
    salida
}

#[cfg(test)]
mod tests {
    use super::*;

    const FICHA: &str = include_str!("../../tests/fixtures/gutenberg_17013.rdf");
    const LIBRO: &str = include_str!("../../tests/fixtures/gutenberg_17340_principio.html");

    #[test]
    fn la_ficha_dice_de_que_va_de_quien_es_y_de_que_trata() {
        let p = leer_ficha(FICHA);
        assert!(p.resumen_de_programa);
        let (que, Escrito::Markdown(resumen)) = &p.textos[0] else {
            panic!("resumen")
        };
        assert_eq!(*que, Que::DeQueVa);
        assert!(
            resumen.contains("Madrid") && !resumen.contains("automatically"),
            "{resumen}"
        );
        assert_eq!(p.al_mes, Some(2_679));
        assert_eq!(p.licencia.as_deref(), Some("Public domain in the USA."));
        assert_eq!(
            p.datos,
            [
                ("Autor", "Benito Pérez Galdós, 1843-1920".to_owned()),
                ("Preparado por", "Chuck Greif".to_owned())
            ]
        );
        assert!(
            p.etiquetas.iter().any(|e| e == "Married women"),
            "{:?}",
            p.etiquetas
        );
        assert!(!p.etiquetas.iter().any(|e| e == "PQ"));
    }

    #[test]
    fn el_indice_de_numeros_encuentra_sus_titulos_y_el_comienzo_es_el_del_libro() {
        let p = leer_libro(LIBRO);
        let capitulos = &p.indice[0].capitulos;
        assert_eq!(capitulos.len(), 22);
        assert_eq!(
            &capitulos[..4],
            [
                "Perdido",
                "Guiado",
                "Un diálogo que servirá de exposición",
                "La familia de piedra"
            ]
        );
        assert!(
            p.comienzo.starts_with("Se puso el sol."),
            "{}",
            &p.comienzo[..60]
        );
    }

    #[test]
    fn las_partes_llevan_dentro_sus_capitulos() {
        let html = "<p><a href=\"#P1\">PARTE PRIMERA</a><a href=\"#a\">-I-</a><a href=\"#b\">-II-</a>\
            <a href=\"#P2\">PARTE SEGUNDA</a><a href=\"#c\">-I-</a></p>\
            <h2><a id=\"a\"></a>-I-</h2><h2>JUANITO SANTA CRUZ</h2><p>x</p>\
            <h2 id=\"b\">-II-<br>Estupiñá</h2><h2 id=\"c\">-I-</h2><h2>Maximiliano Rubín</h2>";
        let p = leer_libro(html);
        assert_eq!(p.indice.len(), 2);
        assert_eq!(p.indice[0].titulo, "Parte primera");
        assert_eq!(p.indice[0].capitulos, ["JUANITO SANTA CRUZ", "Estupiñá"]);
        assert_eq!(p.indice[1].capitulos, ["Maximiliano Rubín"]);
        assert!(!p.solo_numeros);
        // Con solo el principio, faltan: hay que mirar el resto.
        assert!(leer_libro(&html[..170]).solo_numeros);
    }

    #[test]
    fn unas_notas_no_son_un_indice() {
        let html = "<p>Texto<a href=\"#Footnote_1\">[1]</a> y <a href=\"#Page_3\">3</a><a href=\"#x\">4</a></p>";
        assert!(leer_libro(html).indice.is_empty());
        assert_eq!(leer_libro("").comienzo, "");
    }
}
