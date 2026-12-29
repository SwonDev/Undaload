//! LibriVox (vía Internet Archive, `collection:librivoxaudio`), en el idioma que toque: lo dice [`super::lenguas`].
//!
//! La API directa de `librivox.org/api/feed/audiobooks` no filtra por idioma; en cambio la
//! colección oficial `librivoxaudio` en Internet Archive sí permite `language:spa` y expone el
//! archivo `.torrent` oficial, el número de descargas y el tamaño total.

use serde_json::Value;

use crate::category::Category;
use crate::hit::{SearchHit, parse_quality};
use crate::magnet::encode_component;
use crate::net::client::es_url_http;
use crate::source::SourceKind;
use crate::temas::Pedido;

use super::comunes::{fecha, json_u64};
use super::internet_archive::consulta_de_archive;
use super::lenguas;

/// Ruta en `archive.org` para buscar audiolibros de LibriVox.
pub(crate) fn ruta_busqueda(texto: &str) -> String {
    let limpio = consulta_de_archive(texto);
    let filtro = "collection:librivoxaudio";
    let lucene = if limpio.is_empty() {
        filtro.to_owned()
    } else {
        format!("({limpio}) AND {filtro}")
    };
    ruta(&(encode_component(&lucene) + &lenguas::la_exigida(SourceKind::LibriVox)))
}

/// Con la pregunta ya escapada.
fn ruta(q: &str) -> String {
    format!(
        "/advancedsearch.php?q={q}&fl%5B%5D=identifier&fl%5B%5D=title&fl%5B%5D=downloads&fl%5B%5D=item_size&fl%5B%5D=publicdate&fl%5B%5D=licenseurl&fl%5B%5D=rights&fl%5B%5D=language&fl%5B%5D=runtime&fl%5B%5D=creator&fl%5B%5D=subject&sort%5B%5D=downloads+desc&rows=30&output=json"
    )
}

/// Los audiolibros de un tema: primero en el idioma que se pide, y después en cualquiera.
pub(crate) fn rutas_de_tema(pedido: &Pedido) -> Vec<Vec<String>> {
    super::internet_archive::por_tema(pedido, "collection:librivoxaudio", |lucene| {
        ruta(&encode_component(lucene))
    })
}

/// Parsea `response.docs[]` de audiolibros de LibriVox.
pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("librivox: {e}"))?;
    let Some(docs) = v["response"]["docs"].as_array() else {
        return Err("librivox: respuesta sin response.docs".to_owned());
    };
    let mut hits = Vec::new();
    for doc in docs {
        let Some(id) = doc["identifier"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let id_enc = encode_component(id);
        let torrent_url = format!("https://archive.org/download/{id_enc}/{id_enc}_archive.torrent");
        if !es_url_http(&torrent_url) {
            continue;
        }
        let title = doc["title"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id)
            .to_owned();
        let quality = Some(parse_quality(&title));
        let (idioma, lengua) = lenguas::declarado(&doc["language"]);
        let (licencia, restringido) = super::internet_archive::licencia_y_restriccion(doc);
        hits.push(SearchHit {
            title,
            source: SourceKind::LibriVox,
            category: Category::Libros,
            category_code: Some("audiobook".to_owned()),
            infohash: None,
            magnet: None,
            torrent_url: (!restringido).then_some(torrent_url),
            descarga_directa: None,
            idioma,
            trackers: vec![],
            size: json_u64(&doc["item_size"]),
            seeders: None,
            leechers: None,
            file_count: None,
            grabs: json_u64(&doc["downloads"]),
            added: doc["publicdate"].as_str().and_then(fecha),
            imdb_id: None,
            sha256s: vec![],
            quality,
            source_url: Some(format!("https://archive.org/details/{id_enc}")),
            private: false,
            trusted: Some(true),
            tambien_en: vec![],
            video: None,
            procedencia: crate::procedencia::Procedencia {
                licencia: licencia.or_else(|| Some("Dominio público (LibriVox)".to_owned())),
                lengua,
                autor: super::internet_archive::autor(&doc["creator"]),
                segundos: super::internet_archive::segundos(&doc["runtime"]),
                ..Default::default()
            },
        });
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conserva_derechos_de_archive_y_bloquea_prestamos() {
        let body = r#"{"response":{"docs":[
          {"identifier":"libre","title":"Audiolibro abierto","licenseurl":"https://creativecommons.org/publicdomain/zero/1.0/","rights":"Public domain"},
          {"identifier":"prestamo","title":"Audiolibro solo en préstamo","licenseurl":"https://creativecommons.org/publicdomain/zero/1.0/","rights":"Available for borrowing only"}
        ]}}"#;
        let hits = parse(body).expect("respuesta de Internet Archive");
        assert_eq!(hits.len(), 2);
        assert!(hits[0].torrent_url.is_some());
        assert!(
            hits[0]
                .procedencia
                .licencia
                .as_deref()
                .is_some_and(|s| s.contains("Public domain"))
        );
        assert!(hits[1].torrent_url.is_none());
        assert!(
            hits[1]
                .procedencia
                .licencia
                .as_deref()
                .is_some_and(|s| s.contains("borrowing only"))
        );
    }

    #[test]
    fn lee_la_respuesta_guardada_de_librivox_en_espanol() {
        let hits = parse(include_str!("../../tests/fixtures/librivox-ia-es.json"))
            .expect("respuesta de LibriVox guardada");
        assert!(!hits.is_empty());
        assert!(hits.iter().all(|hit| hit.torrent_url.is_some()));
        assert!(hits.iter().any(|hit| {
            hit.procedencia
                .licencia
                .as_deref()
                .is_some_and(|licencia| licencia.starts_with("dominio público"))
        }));
    }

    #[test]
    fn pide_licencia_y_derechos_a_internet_archive() {
        let ruta = ruta_busqueda("Cervantes");
        assert!(ruta.contains("licenseurl"));
        assert!(ruta.contains("rights"));
        assert!(ruta.contains("collection%3Alibrivoxaudio"));
        assert!(ruta.contains("language%3Aspa"));
        assert!(
            ruta.contains("fl%5B%5D=language"),
            "cada uno dice el suyo: {ruta}"
        );
    }

    #[test]
    fn el_idioma_es_el_que_declara_y_nunca_el_del_titulo() {
        let body = r#"{"response":{"docs":[
          {"identifier":"a","title":"Three Hundred Tang Poems, Volume 1","language":"zho"},
          {"identifier":"b","title":"Watchbird","language":["English"]},
          {"identifier":"c","title":"Cuentos en español"},
          {"identifier":"d","title":"Kalevala","language":"fin"}
        ]}}"#;
        let hits = parse(body).expect("se lee");
        let dicen: Vec<_> = hits
            .iter()
            .map(|h| (h.idioma, h.procedencia.lengua))
            .collect();
        use crate::idioma::Idioma;
        assert_eq!(
            dicen,
            [
                (Idioma::Otro, Some("zh")),
                (Idioma::Ingles, None),
                (Idioma::NoDice, None),
                (Idioma::Otro, None),
            ]
        );
    }
}
