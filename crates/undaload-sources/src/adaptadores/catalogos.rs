//! Catálogos de libros, recursos artísticos y publicaciones solo para ver.

use serde_json::Value;

use crate::caratulas;
use crate::category::Category;
use crate::hit::SearchHit;
use crate::idioma::Idioma;
use crate::source::SourceKind;
use crate::texto::desescapar;

use super::comunes::{contiene_todos, json_u64, resultado, texto_json};

pub(crate) fn free_programming_books(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    if cuerpo.trim().is_empty() || !cuerpo.contains("](") {
        return Err("Free Programming Books: el Markdown no trae enlaces".to_owned());
    }
    let palabras = crate::rank::palabras_clave(texto);
    let mut clase = ClaseMarkdown::Libro(None);
    let mut vistos = std::collections::HashSet::new();
    let mut hits = Vec::new();
    for linea in cuerpo.lines() {
        match linea.trim() {
            "<!-- fpb:libros -->" => clase = ClaseMarkdown::Libro(None),
            "<!-- fpb:libros-es -->" => clase = ClaseMarkdown::Libro(Some("es")),
            "<!-- fpb:libros-zh -->" => clase = ClaseMarkdown::Libro(Some("zh")),
            "<!-- fpb:cursos-en -->" => clase = ClaseMarkdown::Curso(Idioma::Ingles),
            "<!-- fpb:cursos-es -->" => clase = ClaseMarkdown::Curso(Idioma::Castellano),
            _ => {}
        }
        let Some((titulo, url, resto)) = enlace_markdown(linea) else {
            continue;
        };
        if !es_url_de_pagina(&url) || !contiene_todos(&titulo, &palabras) {
            continue;
        }
        let url_limpia = url.trim_end_matches('/').to_owned();
        if !vistos.insert(url_limpia.clone()) {
            continue;
        }
        let mut hit = resultado(
            SourceKind::FreeProgrammingBooks,
            Category::Libros,
            match clase {
                ClaseMarkdown::Libro(_) => titulo,
                ClaseMarkdown::Curso(_) => format!("{titulo} · curso de programación"),
            },
        );
        hit.source_url = Some(url_limpia);
        (hit.idioma, hit.procedencia.lengua) = match clase {
            ClaseMarkdown::Libro(en) => super::lenguas::de_codigo(en.unwrap_or_default()),
            ClaseMarkdown::Curso(idioma) => (idioma, None),
        };
        hit.procedencia.autor = autor_markdown(resto);
        hit.procedencia.licencia = licencia_markdown(resto);
        hit.category_code = Some(match clase {
            ClaseMarkdown::Libro(_) => "libro".to_owned(),
            ClaseMarkdown::Curso(_) => "curso".to_owned(),
        });
        hits.push(hit);
    }
    Ok(hits)
}

#[derive(Clone, Copy)]
enum ClaseMarkdown {
    /// Con su idioma, si es de la lista de uno. La general está en inglés y no lo dice.
    Libro(Option<&'static str>),
    Curso(Idioma),
}

fn enlace_markdown(linea: &str) -> Option<(String, String, &str)> {
    let linea = linea.trim_start();
    let linea = linea
        .strip_prefix('*')
        .or_else(|| linea.strip_prefix('-'))?;
    let linea = linea.trim_start();
    let linea = linea.strip_prefix('[')?;
    let (titulo, resto) = linea.split_once("](")?;
    let (url, resto) = resto.split_once(')')?;
    let titulo = titulo.trim();
    (!titulo.is_empty() && !url.is_empty())
        .then(|| (titulo.to_owned(), url.trim().to_owned(), resto))
}

fn autor_markdown(resto: &str) -> Option<String> {
    let autor = resto.trim().strip_prefix('-')?.trim();
    let autor = autor.split(" ( ").next().unwrap_or(autor);
    let autor = autor.split(" (PDF").next().unwrap_or(autor);
    let autor = autor.split(" (HTML").next().unwrap_or(autor);
    let autor = autor.split(" (EPUB").next().unwrap_or(autor);
    limpio(autor).filter(|a| a.len() <= 180)
}

fn licencia_markdown(resto: &str) -> Option<String> {
    let mut desde = 0;
    while let Some(inicio) = resto[desde..].find('(') {
        let inicio = desde + inicio + 1;
        let fin = inicio + resto[inicio..].find(')')?;
        let candidata = resto[inicio..fin].trim();
        let bajo = candidata.to_ascii_lowercase();
        if [
            "cc",
            "creative commons",
            "mit",
            "gpl",
            "apache",
            "bsd",
            "public domain",
        ]
        .iter()
        .any(|marca| bajo.contains(marca))
        {
            return limpio(candidata);
        }
        desde = fin + 1;
    }
    None
}

const FICHA_DE_FREE_TECH_BOOKS: &str = "<article class=\"book-card";

/// Las fichas que trae una página, y cuántas dice que hay: «101 results in the catalog.».
pub(crate) fn fichas_de_free_tech_books(cuerpo: &str) -> (usize, Option<u64>) {
    let total = cuerpo
        .split_once(" results in the catalog")
        .and_then(|(antes, _)| antes.rsplit(['>', '\t', '\n', ' ']).next())
        .and_then(|n| n.replace(',', "").parse().ok());
    (cuerpo.matches(FICHA_DE_FREE_TECH_BOOKS).count(), total)
}

pub(crate) fn free_tech_books(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    if cuerpo.contains("search-no-results") {
        return Ok(Vec::new());
    }
    if !cuerpo.contains("book-card") {
        return Err("FreeTechBooks: la respuesta no trae tarjetas de libros".to_owned());
    }
    let palabras = crate::rank::palabras_clave(texto);
    let mut hits = Vec::new();
    for pieza in cuerpo.split(FICHA_DE_FREE_TECH_BOOKS).skip(1) {
        let Some(titulo) = texto_de_clase(pieza, "book-card__title") else {
            continue;
        };
        if !contiene_todos(&titulo, &palabras) {
            continue;
        }
        let Some(despues_titulo) = pieza.split_once("book-card__title").map(|(_, d)| d) else {
            continue;
        };
        let Some(tag_enlace) = despues_titulo
            .find("<a ")
            .and_then(|i| despues_titulo.get(i..))
            .and_then(|a| a.split('>').next())
        else {
            continue;
        };
        let Some(pagina) = atributo(tag_enlace, "href").filter(|u| es_url_de_pagina(u)) else {
            continue;
        };
        let mut hit = resultado(SourceKind::FreeTechBooks, Category::Libros, titulo);
        hit.source_url = Some(pagina);
        hit.procedencia.autor = texto_de_clase(pieza, "book-card__author");
        hit.procedencia.licencia = texto_de_clase(pieza, "book-card__license");
        hit.category_code = texto_de_clase(pieza, "eyebrow");
        hit.procedencia.miniatura = primera_imagen(pieza).filter(|u| caratulas::admitida(u));
        hits.push(hit);
    }
    Ok(hits)
}

pub(crate) fn openstax(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo)
        .map_err(|_| "OpenStax: el índice no es JSON válido".to_owned())?;
    let Some(libros) = v["books"].as_array() else {
        return Err("OpenStax: el índice no trae libros".to_owned());
    };
    let idioma = match texto_json(&v["meta"]["locale"]) {
        Some("en") => Idioma::Ingles,
        Some("es") => Idioma::Castellano,
        Some(_) => Idioma::Otro,
        None => Idioma::NoDice,
    };
    let palabras = crate::rank::palabras_clave(texto);
    let mut hits = Vec::new();
    for libro in libros {
        if texto_json(&libro["book_state"]) != Some("live") {
            continue;
        }
        let Some(titulo) = texto_json(&libro["title"]) else {
            continue;
        };
        let materias = [&libro["subjects"], &libro["subject_categories"]]
            .into_iter()
            .flat_map(|lista| lista.as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        if !contiene_todos(&format!("{titulo} {}", materias.join(" ")), &palabras) {
            continue;
        }
        let Some(slug) = texto_json(&libro["slug"]).filter(|s| s.starts_with("books/")) else {
            continue;
        };
        let url = texto_json(&libro["webview_rex_link"])
            .filter(|u| es_url_de_pagina(u))
            .map(str::to_owned)
            .unwrap_or_else(|| format!("https://openstax.org/{slug}"));
        let mut hit = resultado(SourceKind::OpenStax, Category::Libros, titulo.to_owned());
        hit.idioma = idioma;
        hit.source_url = Some(url);
        hit.descarga_directa = texto_json(&libro["pdf_url"])
            .filter(|u| u.starts_with("https://assets.openstax.org/"))
            .map(str::to_owned);
        hit.file_count = hit.descarga_directa.as_ref().map(|_| 1);
        hit.category_code = (!materias.is_empty()).then(|| materias.join(" · "));
        // La lista no dice la de cada libro: es la que da su web a todos.
        hit.procedencia.autor = Some("OpenStax, Rice University".to_owned());
        hit.procedencia.licencia = Some("CC BY-NC-SA 4.0".to_owned());
        hit.procedencia.licencia_url =
            Some("https://openstax.org/blog/openstax-licensing".to_owned());
        hit.procedencia.miniatura = texto_json(&libro["cover_url"])
            .filter(|u| caratulas::admitida(u))
            .map(str::to_owned);
        hits.push(hit);
    }
    Ok(hits)
}

/// Fichas de una página llena.
pub(crate) const POR_PAGINA_DE_OPENGAMEART: usize = 24;

/// Las fichas que trae una página. No dice cuántas hay en total.
pub(crate) fn fichas_de_opengameart(cuerpo: &str) -> (usize, Option<u64>) {
    (cuerpo.matches("art-previews-inline").count(), None)
}

pub(crate) fn opengameart(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    if !cuerpo.contains("views-exposed-form-art-search-art-advanced") {
        return Err("OpenGameArt: la respuesta no trae la vista de búsqueda".to_owned());
    }
    let palabras = crate::rank::palabras_clave(texto);
    let posiciones: Vec<usize> = cuerpo
        .match_indices("art-previews-inline")
        .map(|(i, _)| i)
        .collect();
    let mut hits = Vec::new();
    for (indice, posicion) in posiciones.iter().enumerate() {
        let Some(inicio) = cuerpo[..*posicion].rfind("<div") else {
            continue;
        };
        let fin = posiciones
            .get(indice + 1)
            .and_then(|siguiente| cuerpo[..*siguiente].rfind("<div"))
            .unwrap_or_else(|| cuerpo.len().min(posicion.saturating_add(5_000)));
        let Some(pieza) = cuerpo.get(inicio..fin) else {
            continue;
        };
        let Some(titulo) = texto_de_clase(pieza, "art-preview-title") else {
            continue;
        };
        if !contiene_todos(&titulo, &palabras) {
            continue;
        }
        let Some(enlace) = pieza
            .find("<a ")
            .and_then(|i| pieza.get(i..))
            .and_then(|a| a.split('>').next())
            .and_then(|tag| atributo(tag, "href"))
            .filter(|u| u.starts_with("/content/"))
        else {
            continue;
        };
        let mut hit = resultado(
            SourceKind::OpenGameArt,
            Category::Recursos,
            format!("OpenGameArt · {titulo}"),
        );
        hit.source_url = Some(format!("https://opengameart.org{enlace}"));
        hit.procedencia.miniatura = primera_imagen(pieza)
            .filter(|u| u.starts_with("https://opengameart.org/sites/default/files/"))
            .filter(|u| caratulas::admitida(u));
        hits.push(hit);
    }
    Ok(hits)
}

pub(crate) fn looploop(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo)
        .map_err(|_| "LoopLoop: la respuesta no es JSON válido".to_owned())?;
    let Some(paquetes) = v["packs"].as_array() else {
        return Err("LoopLoop: la respuesta no trae paquetes".to_owned());
    };
    let palabras = crate::rank::palabras_clave(texto);
    let mut hits = Vec::new();
    for paquete in paquetes {
        let Some(nombre) = texto_json(&paquete["name"]) else {
            continue;
        };
        let descripcion = texto_json(&paquete["description"]).unwrap_or_default();
        let tags = paquete["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        if !contiene_todos(
            &format!("{nombre} {descripcion} {}", tags.join(" ")),
            &palabras,
        ) {
            continue;
        }
        let Some(pagina) = texto_json(&paquete["sourceUrl"]).filter(|u| es_url_de_pagina(u)) else {
            continue;
        };
        let origen = origen_paquete(pagina);
        let mut hit = resultado(
            SourceKind::LoopLoop,
            Category::Recursos,
            format!("{origen} · {nombre}"),
        );
        hit.source_url = Some(pagina.to_owned());
        hit.category_code = texto_json(&paquete["packType"]).map(str::to_owned);
        hit.procedencia.autor = texto_json(&paquete["author"]).map(str::to_owned);
        hit.procedencia.licencia = texto_json(&paquete["license"])
            .filter(|licencia| !licencia.eq_ignore_ascii_case("unknown"))
            .map(str::to_owned);
        hit.procedencia.miniatura = texto_json(&paquete["thumbnailUrl"])
            .and_then(url_imagen_looploop)
            .filter(|url| caratulas::admitida(url));
        hit.grabs = json_u64(&paquete["downloadCount"]);
        hits.push(hit);
    }
    Ok(hits)
}

fn origen_paquete(url: &str) -> &'static str {
    let Ok(url) = reqwest::Url::parse(url) else {
        return "LoopLoop";
    };
    match url
        .host_str()
        .unwrap_or_default()
        .trim_start_matches("www.")
    {
        "kenney.nl" | "www.kenney.nl" => "Kenney",
        "opengameart.org" => "OpenGameArt",
        host if host.ends_with(".itch.io") || host == "itch.io" => "itch.io",
        "github.com" => "GitHub",
        _ => "LoopLoop",
    }
}

fn url_imagen_looploop(url: &str) -> Option<String> {
    if url.starts_with("https://") {
        return Some(url.to_owned());
    }
    url.strip_prefix("/cdn/asset-packs/")
        .map(|ruta| format!("https://api.looploop.dev/cdn/asset-packs/{ruta}"))
}

fn texto_de_clase(texto: &str, clase: &str) -> Option<String> {
    let posicion = texto.find(clase)?;
    let apertura = texto[..posicion].rfind('<')?;
    let tag = texto.get(apertura + 1..)?.split([' ', '>']).next()?;
    let fin_tag = texto[apertura..].find('>')? + apertura + 1;
    let cierre = format!("</{tag}>");
    let fin = texto[fin_tag..].find(&cierre)? + fin_tag;
    limpio(&texto[fin_tag..fin])
}

fn primera_imagen(texto: &str) -> Option<String> {
    for etiqueta in texto.split("<img ").skip(1) {
        let tag = etiqueta.split('>').next()?;
        if let Some(url) = atributo(tag, "data-src").or_else(|| atributo(tag, "src"))
            && url.starts_with("https://")
        {
            return Some(url);
        }
    }
    None
}

fn atributo(tag: &str, nombre: &str) -> Option<String> {
    for comilla in ['"', '\''] {
        let patron = format!("{nombre}={comilla}");
        let mut desde = 0;
        while let Some(posicion) = tag[desde..].find(&patron) {
            let inicio = desde + posicion;
            if inicio == 0
                || tag.as_bytes()[inicio - 1].is_ascii_whitespace()
                || tag.as_bytes()[inicio - 1] == b'<'
            {
                let valor = inicio + patron.len();
                let fin = tag[valor..].find(comilla)? + valor;
                return Some(tag[valor..fin].to_owned());
            }
            desde = inicio + patron.len();
        }
    }
    None
}

fn limpio(texto: &str) -> Option<String> {
    let mut dentro = false;
    let plano: String = texto
        .chars()
        .filter_map(|c| match c {
            '<' => {
                dentro = true;
                None
            }
            '>' => {
                dentro = false;
                None
            }
            _ if dentro => None,
            c if c.is_control() => Some(' '),
            c => Some(c),
        })
        .collect();
    let plano = desescapar(&plano);
    let plano = plano.split_whitespace().collect::<Vec<_>>().join(" ");
    (!plano.is_empty() && plano.len() <= 500).then_some(plano)
}

fn es_url_de_pagina(url: &str) -> bool {
    url.len() <= 2_000
        && (url.starts_with("https://") || url.starts_with("http://"))
        && reqwest::Url::parse(url).is_ok_and(|u| u.host_str().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_libros_de_la_lista_de_un_idioma_lo_dicen() {
        let cuerpo = "<!-- fpb:libros -->\n* [Rust Book](https://a.example/a)\n\
            <!-- fpb:libros-es -->\n* [El libro de Rust](https://a.example/b)\n\
            <!-- fpb:libros-zh -->\n* [Rust 程序设计](https://a.example/c)\n";
        let hits = free_programming_books(cuerpo, "rust").expect("se lee");
        let dicen: Vec<_> = hits
            .iter()
            .map(|h| (h.idioma, h.procedencia.lengua))
            .collect();
        assert_eq!(
            dicen,
            [
                (Idioma::NoDice, None),
                (Idioma::Castellano, None),
                (Idioma::Otro, Some("zh")),
            ]
        );
    }

    #[test]
    fn libros_y_cursos_leen_los_tres_markdown_guardados() {
        let body = format!(
            "<!-- fpb:libros -->\n{}\n<!-- fpb:cursos-en -->\n{}\n<!-- fpb:cursos-es -->\n{}",
            include_str!("../../tests/fixtures/free-programming-books-python.md"),
            include_str!("../../tests/fixtures/free-courses-en-python.md"),
            include_str!("../../tests/fixtures/free-courses-es-frameworks.md"),
        );
        let libros = free_programming_books(&body, "python").expect("Markdown real");
        assert!(libros.iter().any(|h| {
            h.title == "100 Page Python Intro"
                && h.source_url.as_deref()
                    == Some("https://learnbyexample.github.io/100_page_python_intro")
                && h.procedencia.autor.as_deref() == Some("Sundeep Agarwal")
                && h.category_code.as_deref() == Some("libro")
        }));
        let cursos = free_programming_books(&body, "django").expect("cursos reales");
        assert!(cursos.iter().any(|h| {
            h.title.ends_with(" · curso de programación") && h.idioma == Idioma::Castellano
        }));
    }

    #[test]
    fn que_freetechbooks_no_tenga_el_libro_no_es_que_este_rota() {
        let nada = r#"<body class="search search-no-results"><p>Nothing matched that search.</p>"#;
        assert!(free_tech_books(nada, "quijote").expect("vacía").is_empty());
        assert!(free_tech_books("<body>", "quijote").is_err());
    }

    #[test]
    fn freetechbooks_expone_ficha_licencia_autoria_y_portada() {
        let hits = free_tech_books(
            include_str!("../../tests/fixtures/freetechbooks-python.html"),
            "python",
        )
        .expect("tarjetas reales");
        assert!(!hits.is_empty());
        assert!(hits.iter().any(|h| h.procedencia.licencia.is_some()));
        assert!(hits.iter().any(|h| h.procedencia.miniatura.is_some()));
    }

    #[test]
    fn openstax_usa_el_catalogo_y_solo_declara_el_pdf_oficial() {
        let hits = openstax(
            include_str!("../../tests/fixtures/openstax-computer-science.json"),
            "computer science",
        )
        .expect("catálogo real");
        assert!(!hits.is_empty());
        assert!(hits.iter().all(|h| h.category == Category::Libros));
        assert!(hits.iter().any(|h| h.descarga_directa.is_some()));
        assert!(hits.iter().all(|h| {
            h.procedencia.autor.as_deref() == Some("OpenStax, Rice University")
                && crate::procedencia::uso(h.procedencia.licencia.as_deref())
                    == crate::procedencia::Uso::SinUsoComercial
        }));
    }

    #[test]
    fn opengameart_usa_la_vista_permitida_y_conserva_la_muestra() {
        let hits = opengameart(
            include_str!("../../tests/fixtures/opengameart-wizard.html"),
            "wizard",
        )
        .expect("vista real");
        assert!(!hits.is_empty());
        assert!(hits.iter().all(|h| h.category == Category::Recursos));
        assert!(hits[0].title.starts_with("OpenGameArt · "));
        assert!(hits.iter().any(|h| h.procedencia.miniatura.is_some()));
    }

    #[test]
    fn looploop_muestra_el_origen_y_no_confunde_recuentos_con_tamano() {
        let hits = looploop(
            include_str!("../../tests/fixtures/looploop-wizard.json"),
            "wizard",
        )
        .expect("paquetes reales");
        assert!(!hits.is_empty());
        assert!(hits[0].title.starts_with("itch.io ·"));
        assert!(hits.iter().any(|h| h.title.starts_with("OpenGameArt ·")));
        assert!(hits[0].size.is_none());
        assert!(
            hits[0]
                .source_url
                .as_deref()
                .is_some_and(|u| u.contains("itch.io"))
        );
        assert_eq!(
            origen_paquete("https://kenney.nl/assets/tiny-battle"),
            "Kenney"
        );
        assert_eq!(
            origen_paquete("https://opengameart.org/content/wizard-0"),
            "OpenGameArt"
        );
        assert_eq!(
            origen_paquete("https://luizmelo.itch.io/wizard-pack"),
            "itch.io"
        );
    }
}
