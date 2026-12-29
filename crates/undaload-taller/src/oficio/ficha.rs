//! `ComicInfo.xml`, la ficha que llevan muchos cómics.

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::mensajes::{Fallo, FichaComic, Sentido};

/// Más largo no es una ficha.
pub(super) const TAMANO_MAXIMO: usize = 4 << 20;
/// Lo que se guarda de cada dato.
const LARGO: usize = 4000;

/// Quién hace cada cosa, como lo dice el archivo y como se enseña.
const PAPELES: [(&str, &str); 7] = [
    ("Writer", "Guion"),
    ("Penciller", "Dibujo"),
    ("Inker", "Entintado"),
    ("Colorist", "Color"),
    ("Letterer", "Rotulación"),
    ("CoverArtist", "Portada"),
    ("Translator", "Traducción"),
];

pub(super) fn leer(bytes: &[u8]) -> Result<FichaComic, Fallo> {
    if bytes.len() > TAMANO_MAXIMO {
        return Err(Fallo::Demasiado);
    }
    let texto = String::from_utf8_lossy(bytes);
    let mut lector = Reader::from_str(texto.trim_start_matches('\u{feff}'));
    let mut ficha = FichaComic::default();
    let mut dentro: Vec<String> = Vec::new();
    let mut dicho = String::new();
    loop {
        match lector.read_event() {
            Ok(Event::Start(e)) => {
                dentro.push(e.local_name().as_ref().to_owned());
                dicho.clear();
                pagina(&e, &mut ficha);
            }
            Ok(Event::Empty(e)) => pagina(&e, &mut ficha),
            Ok(Event::Text(t)) => anadir(&mut dicho, &t),
            Ok(Event::CData(t)) => anadir(&mut dicho, &t),
            Ok(Event::GeneralRef(r)) => {
                let suya = match &*r {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => r.resolve_char_ref().ok().flatten(),
                };
                dicho.extend(suya);
            }
            Ok(Event::End(_)) => {
                let Some(nombre) = dentro.pop() else { break };
                // Solo lo de primer nivel: lo demás son páginas.
                if dentro.len() == 1 {
                    poner(&mut ficha, &nombre, dicho.trim());
                }
                dicho.clear();
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) if ficha == FichaComic::default() => return Err(Fallo::Danado),
            // A medias vale lo que se haya leído.
            Err(_) => break,
        }
        if dentro.len() > 32 {
            return Err(Fallo::Danado);
        }
    }
    Ok(ficha)
}

fn anadir(dicho: &mut String, mas: &str) {
    let cabe = LARGO.saturating_sub(dicho.chars().count());
    dicho.extend(
        mas.chars()
            .filter(|c| *c == '\n' || !c.is_control())
            .take(cabe),
    );
}

fn poner(ficha: &mut FichaComic, nombre: &str, dicho: &str) {
    if dicho.is_empty() {
        return;
    }
    let suyo = || Some(dicho.to_owned());
    // Con -1 se dice que no se sabe.
    let numero = || dicho.parse::<i64>().ok().filter(|n| *n > 0);
    match nombre {
        "Title" => ficha.titulo = suyo(),
        "Series" => ficha.serie = suyo(),
        "Number" => ficha.numero = suyo(),
        "Count" => ficha.total = numero().and_then(|n| u32::try_from(n).ok()),
        "Volume" => ficha.volumen = numero().map(|n| n.to_string()),
        "Summary" => ficha.resumen = suyo(),
        "Year" => ficha.ano = numero().and_then(|n| i32::try_from(n).ok()),
        "Publisher" => ficha.editorial = suyo(),
        "Genre" => ficha.generos = suyo(),
        "LanguageISO" => ficha.idioma = suyo(),
        "Manga" => {
            ficha.sentido = match dicho {
                "YesAndRightToLeft" => Some(Sentido::Manga),
                // «Yes» solo dice que es un manga, no hacia dónde se lee.
                "No" => Some(Sentido::Occidental),
                _ => None,
            };
        }
        _ => {
            if let Some((_, papel)) = PAPELES.iter().find(|(suyo, _)| *suyo == nombre) {
                ficha
                    .autores
                    .push((undaload_idioma::texto(papel).to_owned(), dicho.to_owned()));
            }
        }
    }
}

/// `<Page Image="3" DoublePage="true" />`
fn pagina(e: &quick_xml::events::BytesStart<'_>, ficha: &mut FichaComic) {
    if e.local_name().as_ref() != "Page" || ficha.dobles.len() >= 10_000 {
        return;
    }
    let dato = |nombre: &str| {
        e.try_get_attribute(nombre)
            .ok()
            .flatten()
            .map(|a| a.value.into_owned())
    };
    if dato("DoublePage").is_some_and(|d| d.eq_ignore_ascii_case("true"))
        && let Some(cual) = dato("Image").and_then(|i| i.parse().ok())
    {
        ficha.dobles.push(cual);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_lee_la_ficha() {
        let ficha = leer(
            "\u{feff}<?xml version=\"1.0\"?>\n<ComicInfo xmlns:xsi=\"x\">\
             <Title>La niña &amp; el &#241;u</Title><Series>Faros</Series><Number>4.5</Number>\
             <Count>12</Count><Volume>-1</Volume><Year>1927</Year><Writer>Ana, Luis</Writer>\
             <Penciller>Eva</Penciller><Manga>YesAndRightToLeft</Manga>\
             <Pages><Page Image=\"0\" Type=\"FrontCover\"/><Page Image=\"7\" DoublePage=\"true\"/>\
             <Page Image=\"9\" DoublePage=\"True\"><Title>no</Title></Page></Pages></ComicInfo>"
                .as_bytes(),
        )
        .expect("se lee");
        assert_eq!(ficha.titulo.as_deref(), Some("La niña & el ñu"));
        assert_eq!(ficha.serie.as_deref(), Some("Faros"));
        assert_eq!(ficha.numero.as_deref(), Some("4.5"));
        assert_eq!((ficha.total, ficha.ano), (Some(12), Some(1927)));
        assert_eq!((ficha.volumen, ficha.sentido), (None, Some(Sentido::Manga)));
        assert_eq!(ficha.dobles, [7, 9]);
        assert_eq!(ficha.autores.len(), 2);
    }

    #[test]
    fn una_ficha_hostil_no_hace_nada_raro() {
        // Entidades que crecen, un archivo de fuera y mucha profundidad.
        let bomba = "<!DOCTYPE a [<!ENTITY a \"aaaa\"><!ENTITY b \"&a;&a;\"><!ENTITY c SYSTEM \"file:///etc/passwd\">]>\
                     <ComicInfo><Title>x&b;&c;y</Title></ComicInfo>";
        let ficha = leer(bomba.as_bytes()).expect("se lee");
        assert_eq!(ficha.titulo.as_deref(), Some("xy"));
        assert_eq!(leer("<a>".repeat(100).as_bytes()), Err(Fallo::Danado));
        assert!(leer(b"esto no es nada").is_ok_and(|f| f == FichaComic::default()));
        let largo = format!("<ComicInfo><Title>{}</Title></ComicInfo>", "ñ".repeat(9000));
        let ficha = leer(largo.as_bytes()).expect("se lee");
        assert_eq!(ficha.titulo.map(|t| t.chars().count()), Some(LARGO));
    }
}
