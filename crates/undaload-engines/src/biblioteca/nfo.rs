//! Las fichas que Plex, Jellyfin, Kodi e Infuse dejan junto a los archivos: `.nfo`, en XML. Se leen las que haya y se
//! escriben si la persona lo pide.
//!
//! Llegan también dentro de las descargas, así que se leen como lo de fuera: con tope, sin DTD ni entidades, y sin
//! seguir ninguna dirección que lleven.

use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};

/// Una ficha no ocupa más.
const TOPE: u64 = 512 * 1024;
const LARGO: usize = 2_000;
const CORTO: usize = 200;
const CUANTOS: usize = 20;

/// De qué es la ficha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum De {
    #[default]
    Pelicula,
    Serie,
    Episodio,
}

/// Lo que dice una ficha.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nfo {
    pub de: De,
    pub titulo: String,
    pub original: Option<String>,
    pub año: Option<u16>,
    pub sinopsis: String,
    pub generos: Vec<String>,
    pub direccion: Vec<String>,
    /// Quién sale y de qué hace.
    pub reparto: Vec<(String, Option<String>)>,
    /// De cero a diez.
    pub nota: Option<f32>,
    pub minutos: Option<u32>,
    pub imdb: Option<String>,
    /// De un episodio, cuál es.
    pub parte: Option<(u32, u32)>,
}

/// La ficha de una película: «Metropolis.nfo» o «movie.nfo», si en la carpeta no hay otra.
#[must_use]
pub fn de_pelicula(ruta: &Path) -> Option<Nfo> {
    let suya = ruta.with_extension("nfo");
    let general = ruta.with_file_name("movie.nfo");
    [suya, general]
        .iter()
        .find_map(|r| leer(r))
        .filter(|n| n.de == De::Pelicula)
}

/// La de una serie, en su carpeta o en la de encima de la temporada.
#[must_use]
pub fn de_serie(ruta: &Path) -> Option<Nfo> {
    ruta.ancestors()
        .skip(1)
        .take(2)
        .find_map(|c| leer(&c.join("tvshow.nfo")))
        .filter(|n| n.de == De::Serie)
}

/// La carátula que ya está junto a una película o en la carpeta de una serie.
#[must_use]
pub fn caratula(ruta: &Path, de: De) -> Option<PathBuf> {
    const NOMBRES: [&str; 4] = ["poster", "folder", "cover", "movie"];
    const EXTENSIONES: [&str; 4] = ["jpg", "jpeg", "png", "webp"];
    let tallo = ruta.file_stem()?.to_str()?;
    let mut hay = Vec::new();
    if de == De::Pelicula {
        hay.extend([format!("{tallo}-poster"), tallo.to_owned()]);
    }
    hay.extend(NOMBRES.map(str::to_owned));
    let carpetas = if de == De::Pelicula { 1 } else { 2 };
    ruta.ancestors().skip(1).take(carpetas).find_map(|c| {
        hay.iter()
            .flat_map(|n| EXTENSIONES.map(|e| c.join(format!("{n}.{e}"))))
            .find(|r| r.symlink_metadata().is_ok_and(|m| m.is_file()))
    })
}

/// Lee una. Nada si no está, no es XML o no dice cómo se llama: muchos `.nfo` son un dibujo de letras.
#[must_use]
pub fn leer(ruta: &Path) -> Option<Nfo> {
    let datos = ruta.symlink_metadata().ok()?;
    if !datos.is_file() || datos.len() > TOPE {
        return None;
    }
    let mut texto = String::new();
    std::fs::File::open(ruta)
        .ok()?
        .take(TOPE)
        .read_to_string(&mut texto)
        .ok()?;
    entender(&texto)
}

fn entender(texto: &str) -> Option<Nfo> {
    // Kodi admite una dirección suelta detrás del XML.
    let texto = texto.trim_start_matches('\u{feff}').trim();
    let fin = ["</movie>", "</tvshow>", "</episodedetails>"]
        .iter()
        .find_map(|f| Some(texto.find(f)? + f.len()))?;
    let doc = roxmltree::Document::parse(texto.get(..fin)?).ok()?;
    let raiz = doc.root_element();
    let de = match raiz.tag_name().name() {
        "movie" => De::Pelicula,
        "tvshow" => De::Serie,
        "episodedetails" => De::Episodio,
        _ => return None,
    };
    let todos = |campo: &'static str| {
        raiz.children()
            .filter(move |n| n.has_tag_name(campo))
            .filter_map(|n| limpio(n.text()?, CORTO))
            .take(CUANTOS)
    };
    let uno = |campo: &'static str| todos(campo).next();
    let titulo = uno("title")?;
    let largo = |campo: &'static str| {
        let n = raiz.children().find(|n| n.has_tag_name(campo))?;
        limpio(n.text()?, LARGO)
    };
    let reparto = raiz
        .children()
        .filter(|n| n.has_tag_name("actor"))
        .take(CUANTOS)
        .filter_map(|a| {
            let de = |c: &str| {
                let n = a.children().find(|n| n.has_tag_name(c))?;
                limpio(n.text()?, CORTO)
            };
            Some((de("name")?, de("role")))
        })
        .collect();
    let nota = uno("rating").and_then(|n| n.parse().ok()).or_else(|| {
        // Las de ahora: <ratings><rating max="10"><value>.
        let v = raiz.descendants().find(|n| {
            n.has_tag_name("value") && n.parent().is_some_and(|p| p.has_tag_name("rating"))
        })?;
        let maximo: f32 = v
            .parent()?
            .attribute("max")
            .and_then(|m| m.parse().ok())
            .unwrap_or(10.0);
        Some(v.text()?.trim().parse::<f32>().ok()? * 10.0 / maximo)
    });
    let imdb = raiz
        .children()
        .find(|n| n.has_tag_name("uniqueid") && n.attribute("type") == Some("imdb"))
        .and_then(|n| limpio(n.text()?, CORTO))
        .or_else(|| uno("imdbid"))
        .or_else(|| uno("id"))
        .filter(|i| i.starts_with("tt") && i[2..].bytes().all(|b| b.is_ascii_digit()));
    let numero = |campo: &'static str| uno(campo)?.parse::<u32>().ok();
    let año = uno("year")
        .or_else(|| uno("premiered"))
        .or_else(|| uno("aired"))
        .and_then(|a| a.get(..4)?.parse().ok())
        .filter(|a| (1880..2100).contains(a));
    Some(Nfo {
        de,
        original: uno("originaltitle").filter(|o| *o != titulo),
        titulo,
        año,
        sinopsis: largo("plot")
            .or_else(|| largo("outline"))
            .unwrap_or_default(),
        generos: todos("genre")
            .flat_map(|g| {
                g.split('/')
                    .map(|x| x.trim().to_owned())
                    .collect::<Vec<_>>()
            })
            .filter(|g| !g.is_empty())
            .collect(),
        direccion: todos("director").collect(),
        reparto,
        nota: nota.filter(|n| (0.0..=10.0).contains(n) && *n > 0.0),
        minutos: numero("runtime").filter(|m| (1..2_000).contains(m)),
        imdb,
        parte: numero("season").zip(numero("episode")),
    })
}

fn limpio(texto: &str, tope: usize) -> Option<String> {
    let junto: String = texto
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control() && !undaload_sistema::letras::cambia_el_sentido(*c))
        .take(tope)
        .collect();
    (!junto.is_empty()).then_some(junto)
}

/// La ficha escrita como la leen Jellyfin, Kodi y Plex.
#[must_use]
pub fn escribir(n: &Nfo) -> String {
    let etiqueta = match n.de {
        De::Pelicula => "movie",
        De::Serie => "tvshow",
        De::Episodio => "episodedetails",
    };
    let mut x =
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<{etiqueta}>\n");
    let mut poner = |campo: &str, valor: &str| {
        if !valor.is_empty() {
            let _ = writeln!(x, "  <{campo}>{}</{campo}>", escapado(valor));
        }
    };
    poner("title", &n.titulo);
    poner("originaltitle", n.original.as_deref().unwrap_or_default());
    if let Some((t, e)) = n.parte {
        poner("season", &t.to_string());
        poner("episode", &e.to_string());
    }
    poner("year", &n.año.map(|a| a.to_string()).unwrap_or_default());
    poner("plot", &n.sinopsis);
    poner(
        "runtime",
        &n.minutos.map(|m| m.to_string()).unwrap_or_default(),
    );
    poner(
        "rating",
        &n.nota.map(|r| format!("{r:.1}")).unwrap_or_default(),
    );
    for g in &n.generos {
        poner("genre", g);
    }
    for d in &n.direccion {
        poner("director", d);
    }
    if let Some(i) = &n.imdb {
        let _ = writeln!(
            x,
            "  <uniqueid type=\"imdb\" default=\"true\">{}</uniqueid>",
            escapado(i)
        );
    }
    for (nombre, papel) in &n.reparto {
        let _ = write!(x, "  <actor><name>{}</name>", escapado(nombre));
        if let Some(p) = papel {
            let _ = write!(x, "<role>{}</role>", escapado(p));
        }
        x.push_str("</actor>\n");
    }
    let _ = writeln!(x, "</{etiqueta}>");
    x
}

fn escapado(texto: &str) -> String {
    texto
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_se_escribe_se_vuelve_a_leer_igual() {
        let n = Nfo {
            de: De::Pelicula,
            titulo: "Metrópolis & <más>".into(),
            original: Some("Metropolis".into()),
            año: Some(1927),
            sinopsis: "Una ciudad. Arriba, unos; abajo, otros.".into(),
            generos: vec!["Ciencia ficción".into(), "Drama".into()],
            direccion: vec!["Fritz Lang".into()],
            reparto: vec![
                ("Brigitte Helm".into(), Some("Maria".into())),
                ("Otro".into(), None),
            ],
            nota: Some(8.3),
            minutos: Some(153),
            imdb: Some("tt0017136".into()),
            parte: None,
        };
        assert_eq!(entender(&escribir(&n)), Some(n));
        let e = Nfo {
            de: De::Episodio,
            titulo: "Libertad".into(),
            parte: Some((1, 3)),
            ..Nfo::default()
        };
        assert_eq!(entender(&escribir(&e)), Some(e));
    }

    #[test]
    fn se_leen_las_de_otros_programas() {
        let kodi = "\u{feff}<?xml version=\"1.0\"?><tvshow><title>Silo</title><premiered>2023-05-05</premiered>\
            <ratings><rating name=\"x\" max=\"5\"><value>4</value></rating></ratings>\
            <genre>Drama / Misterio</genre></tvshow>\nhttps://ejemplo.org/1";
        let n = entender(kodi).expect("se lee");
        assert_eq!((n.de, n.año, n.nota), (De::Serie, Some(2023), Some(8.0)));
        assert_eq!(n.generos, ["Drama", "Misterio"]);
    }

    /// Llegan con las descargas.
    #[test]
    fn lo_hostil_y_los_dibujos_no_dicen_nada() {
        let bomba = "<!DOCTYPE x [<!ENTITY a \"aaaa\"><!ENTITY b \"&a;&a;\">]><movie><title>&b;</title></movie>";
        assert_eq!(entender(bomba), None, "sin DTD");
        let externa = "<!DOCTYPE x [<!ENTITY a SYSTEM \"file:///etc/passwd\">]><movie><title>&a;</title></movie>";
        assert_eq!(entender(externa), None);
        assert_eq!(entender("▄▄▄ GRUPO ▄▄▄ presenta"), None);
        assert_eq!(entender("<movie><title></title></movie>"), None);
        assert_eq!(entender("<movie><title>x"), None);
        let hondo = format!("<movie>{}</movie>", "<a>".repeat(200_000));
        assert_eq!(entender(&hondo), None);
        let n =
            entender("<movie><title>a\u{202e}b</title><id>tt1\" onload</id></movie>").expect("sí");
        assert_eq!((n.titulo.as_str(), n.imdb), ("ab", None));
    }
}
