//! Bibliotecas y juegos con metadatos de sus catálogos. Estos adaptadores solo normalizan respuestas
//! guardadas o recibidas por el cliente común; no abren rutas privadas ni resuelven enlaces ajenos.

use serde_json::Value;

use crate::category::Category;
use crate::hit::SearchHit;
use crate::idioma::Idioma;
use crate::juego::{Juego, Permiso};
use crate::magnet::encode_component;
use crate::source::SourceKind;

use super::comunes::{contiene_todos, fecha, resultado, texto_json};

pub(crate) fn ruta_gallica(texto: &str) -> String {
    let cql = format!("gallica all \"{}\"", texto.trim().replace('"', " "));
    format!(
        "/recherche/sru/gallica/1.0.0/sru?version=1.2&operation=searchRetrieve&query={}&maximumRecords=25&recordSchema=unimarcxchange",
        encode_component(&cql)
    )
}

pub(crate) fn ruta_europe_pmc(texto: &str) -> String {
    let query = format!("({}) AND OPEN_ACCESS:Y", texto.trim());
    format!(
        "/europepmc/webservices/rest/search?query={}&format=json&pageSize=25",
        encode_component(&query)
    )
}

pub(crate) fn ruta_met(texto: &str) -> String {
    format!(
        "/public/collection/v1.1/search?q={}&isPublicDomain=true&limit=100&offset=0",
        encode_component(texto.trim())
    )
}

/// Los registros que trae una página, y cuántos dice que hay.
pub(crate) fn registros_de_gallica(cuerpo: &str) -> (usize, Option<u64>) {
    let total = cuerpo
        .split_once("numberOfRecords>")
        .and_then(|(_, resto)| resto.split('<').next()?.trim().parse().ok());
    (cuerpo.matches("<srw:record>").count(), total)
}

pub(crate) fn parse_gallica(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    use quick_xml::events::Event;

    #[derive(Default)]
    struct Registro {
        title: String,
        creator: String,
        date: String,
        identifier: String,
        rights: String,
        format: String,
        kind: String,
    }

    let mut lector = quick_xml::Reader::from_str(cuerpo);
    lector.config_mut().trim_text(true);
    let (mut registros, mut actual, mut campo) = (Vec::new(), None::<Registro>, String::new());
    loop {
        match lector.read_event() {
            Ok(Event::Start(e)) => {
                let nombre = e.local_name().as_ref().to_owned();
                if nombre == "record" {
                    actual = Some(Registro::default());
                }
                campo = nombre;
            }
            Ok(Event::Text(t)) => {
                if let Some(registro) = actual.as_mut() {
                    let valor = t.xml10_content();
                    match campo.as_str() {
                        "title" => registro.title.push_str(&valor),
                        "creator" => registro.creator.push_str(&valor),
                        "date" => registro.date.push_str(&valor),
                        "identifier" => registro.identifier.push_str(&valor),
                        "rights" => registro.rights.push_str(&valor),
                        "format" => registro.format.push_str(&valor),
                        "type" => registro.kind.push_str(&valor),
                        _ => {}
                    }
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let Some(registro) = actual.as_mut() {
                    let valor = r.resolve_char_ref().ok().flatten().or_else(|| {
                        quick_xml::escape::resolve_predefined_entity(&r)
                            .and_then(|s| s.chars().next())
                    });
                    if let Some(valor) = valor {
                        match campo.as_str() {
                            "title" => registro.title.push(valor),
                            "creator" => registro.creator.push(valor),
                            "identifier" => registro.identifier.push(valor),
                            "rights" => registro.rights.push(valor),
                            "format" => registro.format.push(valor),
                            "type" => registro.kind.push(valor),
                            _ => {}
                        }
                    }
                }
            }
            Ok(Event::End(e)) => {
                let nombre = e.local_name().as_ref().to_owned();
                if nombre == "record"
                    && let Some(registro) = actual.take()
                {
                    registros.push(registro);
                }
                campo.clear();
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(format!("Gallica XML: {e}")),
        }
    }
    Ok(registros
        .into_iter()
        .filter_map(|r| {
            let title = r.title.trim();
            if title.is_empty() {
                return None;
            }
            let ark = r
                .identifier
                .split("ark:/")
                .nth(1)
                .map(|s| format!("https://gallica.bnf.fr/ark:/{}", s.trim_matches('/')))
                .filter(|s| s.len() < 500 && !s.contains(char::is_whitespace));
            let metadatos = format!("{} {}", r.format, r.kind).to_ascii_lowercase();
            let categoria = if ["score", "partition", "musique", "music"]
                .iter()
                .any(|palabra| metadatos.contains(palabra))
            {
                Category::Music
            } else if ["film", "video", "cinema"]
                .iter()
                .any(|palabra| metadatos.contains(palabra))
            {
                Category::Movies
            } else if ["book", "text", "periodical", "newspaper", "livre", "presse"]
                .iter()
                .any(|palabra| metadatos.contains(palabra))
            {
                Category::Libros
            } else {
                Category::Otros
            };
            let mut hit = resultado(SourceKind::Gallica, categoria, title.to_owned());
            hit.source_url = ark.or_else(|| {
                r.identifier
                    .trim()
                    .strip_prefix("https://gallica.bnf.fr/")
                    .map(|p| format!("https://gallica.bnf.fr/{p}"))
            });
            if let Some(id) = hit
                .source_url
                .as_deref()
                .and_then(|url| url.strip_prefix("https://gallica.bnf.fr/ark:/"))
            {
                hit.procedencia.muestras.push(format!(
                    "https://gallica.bnf.fr/iiif/ark:/{id}/f1/full/1200,/0/native.jpg"
                ));
            }
            hit.added = fecha(r.date.trim());
            hit.procedencia.autor =
                (!r.creator.trim().is_empty()).then(|| r.creator.trim().to_owned());
            hit.procedencia.licencia =
                (!r.rights.trim().is_empty()).then(|| r.rights.trim().to_owned());
            if hit.source_url.is_some() {
                Some(hit)
            } else {
                None
            }
        })
        .collect())
}

pub(crate) fn parse_europe_pmc(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("Europe PMC: {e}"))?;
    let lista = v["resultList"]["result"]
        .as_array()
        .ok_or_else(|| "Europe PMC: respuesta sin artículos".to_owned())?;
    Ok(lista
        .iter()
        .filter_map(|r| {
            if texto_json(&r["isOpenAccess"]) != Some("Y") {
                return None;
            }
            let titulo = texto_json(&r["title"])?;
            let id = texto_json(&r["id"])?;
            let clase = texto_json(&r["source"]).unwrap_or("MED");
            let mut hit = resultado(SourceKind::EuropePmc, Category::Otros, titulo.to_owned());
            hit.source_url = Some(format!("https://europepmc.org/article/{clase}/{id}"));
            hit.procedencia.autor = texto_json(&r["authorString"]).map(str::to_owned);
            hit.procedencia.doi = texto_json(&r["doi"]).and_then(crate::procedencia::doi);
            hit.added = texto_json(&r["firstPublicationDate"]).and_then(fecha);
            Some(hit)
        })
        .collect())
}

pub(crate) fn parse_met(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("The Met: {e}"))?;
    let Some(ids) = v["objectIDs"].as_array() else {
        return Ok(Vec::new());
    };
    Ok(ids
        .iter()
        .filter_map(Value::as_u64)
        .take(100)
        .map(|id| {
            let mut hit = resultado(
                SourceKind::Met,
                Category::Recursos,
                format!("Objeto de The Met #{id}"),
            );
            hit.source_url = Some(format!(
                "https://www.metmuseum.org/art/collection/search/{id}"
            ));
            hit.procedencia.autor = Some("The Metropolitan Museum of Art".to_owned());
            hit.procedencia.licencia =
                Some("Dominio público (objetos filtrados por API)".to_owned());
            hit
        })
        .collect())
}

/// Convierte el detalle de un objeto en una ficha con su título y, si el museo marca dominio público,
/// la imagen primaria de su API.
pub fn parse_met_detalle(cuerpo: &str) -> Result<Option<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("The Met: {e}"))?;
    if v["isPublicDomain"] != Value::Bool(true) {
        return Ok(None);
    }
    let Some(id) = v["objectID"].as_u64() else {
        return Ok(None);
    };
    let titulo = texto_json(&v["title"]).unwrap_or("Objeto sin título");
    let mut hit = resultado(SourceKind::Met, Category::Recursos, titulo.to_owned());
    hit.source_url = Some(format!(
        "https://www.metmuseum.org/art/collection/search/{id}"
    ));
    hit.descarga_directa = texto_json(&v["primaryImage"])
        .filter(|url| url.starts_with("https://images.metmuseum.org/"))
        .map(str::to_owned);
    hit.procedencia.autor = texto_json(&v["artistDisplay"]).map(str::to_owned);
    hit.procedencia.licencia = Some("Dominio público (The Met Open Access)".to_owned());
    hit.procedencia.miniatura = texto_json(&v["primaryImageSmall"])
        .filter(|url| url.starts_with("https://images.metmuseum.org/"))
        .map(str::to_owned);
    hit.procedencia.muestras = std::iter::once(&v["primaryImage"])
        .chain(v["additionalImages"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .filter(|url| url.starts_with("https://images.metmuseum.org/") && url.len() <= 1_500)
        .take(12)
        .map(str::to_owned)
        .collect();
    Ok(Some(hit))
}

/// API de búsqueda Homebrew Hub. Filtra la clase real de entrada, plataforma y autor; el parámetro
/// `type=homebrew` es una categoría del API, no una prueba de que el elemento sea un juego.
pub(crate) fn parse_homebrew_hub(
    cuerpo: &str,
    texto: &str,
) -> Result<Vec<(SearchHit, Juego)>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("Homebrew Hub: {e}"))?;
    let lista = v["entries"]
        .as_array()
        .ok_or_else(|| "Homebrew Hub: respuesta sin entradas".to_owned())?;
    let palabras = crate::rank::palabras_clave(texto);
    Ok(lista
        .iter()
        .filter_map(|e| {
            let tag = texto_json(&e["typetag"])?;
            let plataforma = texto_json(&e["platform"])?;
            let autor = texto_json(&e["developer"])?;
            if tag != "game" || !["GB", "GBC", "GBA", "NES"].contains(&plataforma) {
                return None;
            }
            let slug = texto_json(&e["slug"])?;
            let titulo = texto_json(&e["title"])?;
            if slug.len() > 120
                || slug
                    .bytes()
                    .any(|b| !(b.is_ascii_alphanumeric() || b == b'-'))
                || !contiene_todos(titulo, &palabras)
            {
                return None;
            }
            let licencia = texto_json(&e["license"]).and_then(super::licencias::abierta);
            let pagina = texto_json(&e["website"])
                .filter(|url| {
                    reqwest::Url::parse(url).is_ok_and(|u| {
                        u.scheme() == "https"
                            && u.host_str().is_some()
                            && u.username().is_empty()
                            && u.password().is_none()
                    })
                })
                .map(str::to_owned)
                .unwrap_or_else(|| format!("https://hh3.gbdev.io/api/entry/{slug}.json"));
            let mut hit = resultado(SourceKind::HomebrewHub, Category::Games, titulo.to_owned());
            hit.source_url = Some(pagina);
            hit.procedencia.autor = Some(autor.to_owned());
            hit.procedencia.licencia = texto_json(&e["license"]).map(str::to_owned);
            hit.descarga_directa = licencia
                .as_ref()
                .and_then(|_| archivo_homebrew_hub(e, slug));
            hit.idioma = Idioma::NoDice;
            let juego = Juego {
                idioma: None,
                permiso: licencia.map_or(Permiso::SinComprobar, Permiso::Dado),
                encaje: crate::juego::Encaje::No,
                ..Juego::default()
            };
            Some((hit, juego))
        })
        .collect())
}

fn archivo_homebrew_hub(entrada: &Value, slug: &str) -> Option<String> {
    let archivo = entrada["files"].as_array()?.iter().find(|archivo| {
        archivo["default"] == Value::Bool(true) && archivo["playable"] == Value::Bool(true)
    })?;
    let nombre = texto_json(&archivo["filename"])?;
    if nombre.len() > 160
        || !nombre
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        || nombre.starts_with('.')
    {
        return None;
    }
    Some(format!(
        "https://hh3.gbdev.io/api/entry/{slug}/{}",
        encode_component(nombre)
    ))
}

/// WordPress tipa las ediciones como páginas; solo se leen listas «Submitted games» de ediciones.
pub(crate) fn parse_msxdev(cuerpo: &str, texto: &str) -> Result<Vec<(SearchHit, Juego)>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("MSXdev: {e}"))?;
    let lista = v
        .as_array()
        .ok_or_else(|| "MSXdev: respuesta sin páginas".to_owned())?;
    let pagina = lista
        .iter()
        .filter_map(|p| {
            let slug = texto_json(&p["slug"])?;
            let numero = slug.strip_prefix("msxdev")?.parse::<u32>().ok()?;
            let contenido = texto_json(&p["content"]["rendered"])?;
            contenido
                .to_ascii_lowercase()
                .contains("submitted games")
                .then_some((numero, p, contenido))
        })
        .max_by_key(|(numero, _, _)| *numero);
    let Some((_, pagina, html)) = pagina else {
        return Ok(Vec::new());
    };
    let parent = texto_json(&pagina["link"])
        .filter(|url| url.starts_with("https://www.msxdev.org/"))
        .unwrap_or("https://www.msxdev.org/");
    let lower = html.to_ascii_lowercase();
    let Some(seccion) = lower.find("submitted games") else {
        return Ok(Vec::new());
    };
    let cuerpo_seccion = &html[seccion..];
    let Some(inicio_lista) = cuerpo_seccion.to_ascii_lowercase().find("<ul") else {
        return Ok(Vec::new());
    };
    let lista = &cuerpo_seccion[inicio_lista..];
    let palabras = crate::rank::palabras_clave(texto);
    let mut salida = Vec::new();
    let mut resto = lista;
    while let Some(inicio) = resto.find("<li") {
        let luego = &resto[inicio..];
        let Some(fin) = luego.find("</li>") else {
            break;
        };
        let item = &luego[..fin];
        let Some(anchor) = item.find("<a ") else {
            resto = &luego[fin + 5..];
            continue;
        };
        let Some(href_ini) = item[anchor..].find("href=\"").map(|i| anchor + i + 6) else {
            resto = &luego[fin + 5..];
            continue;
        };
        let Some(href_fin) = item[href_ini..].find('"').map(|i| href_ini + i) else {
            resto = &luego[fin + 5..];
            continue;
        };
        let url = html_unescape(&item[href_ini..href_fin]);
        let Some(titulo_ini) = item[href_fin..].find('>').map(|i| href_fin + i + 1) else {
            resto = &luego[fin + 5..];
            continue;
        };
        let Some(titulo_fin) = item[titulo_ini..].find("</a>").map(|i| titulo_ini + i) else {
            resto = &luego[fin + 5..];
            continue;
        };
        let title = html_unescape(&texto_sin_tags(&item[titulo_ini..titulo_fin]));
        let resto_item = html_unescape(&texto_sin_tags(&item[titulo_fin + 4..]));
        let autor = resto_item
            .rsplit_once(" by ")
            .map_or_else(String::new, |(_, autor)| autor.trim().to_owned());
        let url_limpia = if url.to_ascii_lowercase().ends_with(".zip") {
            parent.to_owned()
        } else {
            url
        };
        if !title.is_empty()
            && !autor.is_empty()
            && url_limpia.starts_with("https://www.msxdev.org/")
            && contiene_todos(&title, &palabras)
        {
            let mut hit = resultado(SourceKind::MsxDev, Category::Games, title);
            hit.source_url = Some(url_limpia);
            hit.procedencia.autor = Some(autor);
            hit.procedencia.licencia = Some(
                "Permiso de descarga por confirmar en la ficha y las reglas de su edición"
                    .to_owned(),
            );
            salida.push((
                hit,
                Juego {
                    permiso: Permiso::SinComprobar,
                    encaje: crate::juego::Encaje::No,
                    ..Juego::default()
                },
            ));
        }
        resto = &luego[fin + 5..];
    }
    Ok(salida)
}

fn texto_sin_tags(html: &str) -> String {
    let mut texto = String::new();
    let mut dentro = false;
    for ch in html.chars() {
        match ch {
            '<' => dentro = true,
            '>' => dentro = false,
            _ if !dentro => texto.push(ch),
            _ => {}
        }
    }
    texto
}

fn html_unescape(html: &str) -> String {
    let mut salida = String::with_capacity(html.len());
    let mut resto = html;
    while let Some(i) = resto.find('&') {
        salida.push_str(&resto[..i]);
        let despues = &resto[i + 1..];
        let Some(fin) = despues.find(';').filter(|fin| *fin < 12) else {
            salida.push('&');
            resto = despues;
            continue;
        };
        let entidad = &despues[..fin];
        let valor = if let Some(numero) = entidad.strip_prefix("#x") {
            u32::from_str_radix(numero, 16)
                .ok()
                .and_then(char::from_u32)
        } else if let Some(numero) = entidad.strip_prefix('#') {
            numero.parse::<u32>().ok().and_then(char::from_u32)
        } else {
            match entidad {
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "lt" => Some('<'),
                "gt" => Some('>'),
                _ => None,
            }
        };
        if let Some(ch) = valor {
            salida.push(ch);
            resto = &despues[fin + 1..];
        } else {
            salida.push('&');
            resto = despues;
        }
    }
    salida.push_str(resto);
    salida
}

/// Lista permitida de MAME, guardada desde su página oficial. Cada enlace es una ficha del propio
/// mamedev.org; el conector no genera enlaces de descarga alternativos.
pub(crate) fn parse_mame(texto: &str) -> Result<Vec<(SearchHit, Juego)>, String> {
    let cuerpo = include_str!("../../tests/fixtures/mame-roms.html");
    let palabras = crate::rank::palabras_clave(texto);
    let mut salida = Vec::new();
    for linea in cuerpo.lines() {
        let Some((antes, resto)) = linea.split_once("<a href=\"") else {
            continue;
        };
        let _ = antes;
        let Some((slug, despues)) = resto.split_once("\">") else {
            continue;
        };
        let Some((titulo, _)) = despues.split_once("</a>") else {
            continue;
        };
        if slug.is_empty()
            || slug.contains(['/', '?', '#', ':'])
            || titulo.contains('<')
            || !contiene_todos(titulo, &palabras)
        {
            continue;
        }
        let mut hit = resultado(
            SourceKind::Mame,
            Category::Games,
            titulo.replace("&amp;", "&"),
        );
        hit.source_url = Some(format!("https://www.mamedev.org/roms/{slug}/"));
        hit.procedencia.autor = Some("MAME y los titulares que autorizaron esta lista".to_owned());
        hit.procedencia.licencia =
            Some("Autorizado para descarga gratuita no comercial desde MAME".to_owned());
        salida.push((
            hit,
            Juego {
                permiso: Permiso::Dado(
                    "MAME autoriza su descarga gratuita no comercial desde su web".to_owned(),
                ),
                encaje: crate::juego::Encaje::No,
                ..Juego::default()
            },
        ));
    }
    Ok(salida)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallica_usa_el_indice_de_todos_los_campos() {
        let ruta = ruta_gallica("mapa antiguo");
        assert!(ruta.contains("gallica%20all%20%22mapa%20antiguo%22"));
        let hits = parse_gallica(include_str!(
            "../../tests/fixtures/gallica-cambio-climatico.xml"
        ))
        .expect("respuesta SRU guardada");
        assert!(!hits.is_empty());
        assert!(hits.len() <= 10);
        assert!(
            hits[0]
                .source_url
                .as_deref()
                .is_some_and(|url| url.starts_with("https://gallica.bnf.fr/ark:/"))
        );
    }

    #[test]
    fn europe_pmc_solo_conserva_registros_oa_con_enlace_de_editor() {
        let body = r#"{"resultList":{"result":[{"id":"123","source":"MED","title":"Texto abierto","isOpenAccess":"Y","doi":"10.1234/abc"},{"id":"124","title":"Cerrado","isOpenAccess":"N"}]}}"#;
        let hits = parse_europe_pmc(body).expect("JSON");
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].source_url.as_deref(),
            Some("https://europepmc.org/article/MED/123")
        );
        assert_eq!(hits[0].procedencia.doi.as_deref(), Some("10.1234/abc"));
        assert!(
            !parse_europe_pmc(include_str!(
                "../../tests/fixtures/europepmc-cambio-climatico.json"
            ))
            .expect("respuesta REST guardada")
            .is_empty()
        );
    }

    #[test]
    fn met_restringe_dominio_publico_y_fija_host_de_imagen() {
        let search = r#"{"total":2,"objectIDs":[10,11]}"#;
        assert_eq!(parse_met(search).expect("búsqueda").len(), 2);
        let detail = r#"{"objectID":10,"title":"Mapa","isPublicDomain":true,"primaryImage":"https://images.metmuseum.org/a.jpg","primaryImageSmall":"https://images.metmuseum.org/s.jpg"}"#;
        let hit = parse_met_detalle(detail)
            .expect("detalle")
            .expect("público");
        assert_eq!(
            hit.descarga_directa.as_deref(),
            Some("https://images.metmuseum.org/a.jpg")
        );
        let privado = detail.replace("true", "false");
        assert!(
            parse_met_detalle(&privado)
                .expect("detalle privado")
                .is_none()
        );
        assert!(
            !parse_met(include_str!("../../tests/fixtures/met-arte-mexicano.json"))
                .expect("respuesta de búsqueda guardada")
                .is_empty()
        );
    }

    #[test]
    fn hub_no_confunde_el_filtro_homebrew_con_el_tipo_de_juego() {
        let body = r#"{"entries":[{"slug":"demo","title":"Demo","typetag":"demo","platform":"GB","developer":"Autora"},{"slug":"juego","title":"Juego de prueba","typetag":"game","platform":"GBC","developer":"Autora","website":"https://autora.example/juego"},{"slug":"sin-autor","title":"Juego sin autor","typetag":"game","platform":"NES","developer":""}]}"#;
        let hits = parse_homebrew_hub(body, "juego").expect("API");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0.procedencia.autor.as_deref(), Some("Autora"));
        assert_eq!(
            hits[0].0.source_url.as_deref(),
            Some("https://autora.example/juego")
        );
        assert!(
            parse_homebrew_hub(
                include_str!("../../tests/fixtures/homebrewhub-control.json"),
                "snake"
            )
            .expect("control guardado")
            .is_empty()
        );
    }

    #[test]
    fn hub_solo_ofrece_el_rom_autorizado_por_una_licencia_abierta() {
        let body = r#"{"entries":[
          {"slug":"rom-autorizado","title":"Puzzle GB","typetag":"game","platform":"GB","developer":"Autora","license":"MIT","files":[{"default":true,"playable":true,"filename":"puzzle.gb"}]},
          {"slug":"rom-sin-licencia","title":"Puzzle GBC","typetag":"game","platform":"GBC","developer":"Autora","files":[{"default":true,"playable":true,"filename":"puzzle.gbc"}]}
        ]}"#;
        let juegos = parse_homebrew_hub(body, "Puzzle").expect("API");
        assert_eq!(juegos.len(), 2);
        assert_eq!(
            juegos[0].0.descarga_directa.as_deref(),
            Some("https://hh3.gbdev.io/api/entry/rom-autorizado/puzzle.gb")
        );
        assert!(juegos[1].0.descarga_directa.is_none());
    }

    #[test]
    fn msxdev_lee_la_lista_de_juegos_y_no_la_pagina_de_edicion() {
        let body = include_str!("../../tests/fixtures/msxdev-pages-search.json");
        let games = parse_msxdev(body, "Trix").expect("página de WordPress");
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].0.title, "Trix");
        assert_eq!(games[0].0.procedencia.autor.as_deref(), Some("Bruma77"));
        assert!(
            parse_msxdev(body, "MSXdev 2004")
                .expect("consulta sin coincidencia")
                .is_empty()
        );
    }

    #[test]
    fn mame_solo_enlaza_fichas_de_su_lista_oficial() {
        let juegos = parse_mame("").expect("catálogo");
        assert_eq!(juegos.len(), 28);
        assert!(juegos.iter().all(|(h, _)| {
            h.source_url
                .as_deref()
                .is_some_and(|url| url.starts_with("https://www.mamedev.org/roms/"))
        }));
    }
}
