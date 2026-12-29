use crate::category::Category;
use crate::hash::InfoHash;
use crate::hit::{SearchHit, parse_quality};
use crate::net::client::es_url_http;
use crate::rank::palabras_clave;
use crate::source::SourceKind;

use super::comunes::{contiene_todos, fecha, tamaño};
use super::rss::rss_items;

/// Coincidencias que se devuelven como mucho: son miles y vienen de la más nueva a la más vieja.
const MAXIMO: usize = 500;

/// Academic Torrents: el catálogo entero (`database.xml`) en RSS, con `infohash`, `size`, `category` y `description`.
/// Se filtra en local exigiendo que todas las palabras de `texto` aparezcan en el elemento.
pub(crate) fn parse(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    let items = rss_items(cuerpo).map_err(|e| format!("academictorrents: {e}"))?;
    let tokens = palabras_clave(texto);
    let mut hits = Vec::new();
    for mut item in items {
        if hits.len() == MAXIMO {
            break;
        }
        let cat_texto = item.campo("category").unwrap_or("");
        let pajar = format!("{} {} {}", item.title, item.description, cat_texto);
        if !contiene_todos(&pajar, &tokens) {
            continue;
        }
        let Some(infohash) = item.campo("infohash").and_then(InfoHash::parse) else {
            continue;
        };
        let category = categoria_academica(&item.title, &item.description, cat_texto);
        let category_code = (!cat_texto.is_empty()).then(|| cat_texto.to_owned());
        let size = item.campo("size").and_then(tamaño);
        let added = item.campo("pubdate").and_then(fecha);
        let source_url = item
            .guid
            .take()
            .filter(|u| es_url_http(u))
            .or_else(|| item.link.take().filter(|u| es_url_http(u)));
        let quality = Some(parse_quality(&item.title));
        let idioma = crate::idioma::detectar(&item.title);
        // Su `.torrent` trae el rastreador propio y las semillas web.
        let torrent_url = format!("https://academictorrents.com/download/{infohash}.torrent");
        hits.push(SearchHit {
            title: item.title,
            source: SourceKind::AcademicTorrents,
            category,
            category_code,
            infohash: Some(infohash),
            magnet: None,
            torrent_url: Some(torrent_url),
            descarga_directa: None,
            idioma,
            trackers: vec![],
            size,
            seeders: None,
            leechers: None,
            file_count: None,
            grabs: None,
            added,
            imdb_id: None,
            sha256s: vec![],
            quality,
            source_url,
            private: false,
            trusted: None,
            tambien_en: vec![],
            video: None,
            procedencia: Default::default(),
        });
    }
    Ok(hits)
}

fn categoria_academica(title: &str, desc: &str, cat: &str) -> Category {
    let texto = format!("{title} {cat} {desc}").to_ascii_lowercase();
    const MODELO: [&str; 6] = [
        "model",
        "weights",
        "llm",
        "gguf",
        "safetensors",
        "checkpoint",
    ];
    if MODELO.iter().any(|clave| texto.contains(clave)) {
        Category::Modelos
    } else {
        Category::Otros
    }
}
