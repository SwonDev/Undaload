//! Wikimedia Commons (vídeo y audio libres): API MediaWiki sin clave con descarga directa HTTPS
//! (`.webm`, `.ogv`, `.mp4`, `.ogg`, `.flac`…).

use serde_json::Value;

use crate::category::Category;
use crate::hit::{SearchHit, parse_quality};
use crate::idioma::detectar;
use crate::magnet::encode_component;
use crate::net::client::es_url_http;
use crate::procedencia::Procedencia;
use crate::source::SourceKind;

use super::comunes::{json_u64, recortado};

/// Ruta de búsqueda en el espacio de nombres `File:` (`ns=6`): grabaciones al pedir música y vídeos
/// en lo demás. En una búsqueda general el audio llenaría la lista de pronunciaciones sueltas.
pub(crate) fn ruta_busqueda(texto: &str, categoria: Option<Category>) -> String {
    let tipo = if categoria == Some(Category::Music) {
        "filetype:audio"
    } else if categoria == Some(Category::Recursos) {
        "filetype:bitmap"
    } else {
        "filetype:video"
    };
    // Los buscadores de MediaWiki no pasan de 300 letras.
    let limpia = recortado(texto, 280);
    let consulta = if limpia.is_empty() {
        tipo.to_owned()
    } else {
        format!("{tipo} {limpia}")
    };
    let q = encode_component(&consulta);
    format!(
        "/w/api.php?action=query&generator=search&gsrsearch={q}&gsrnamespace=6&gsrlimit=20&prop=imageinfo&iiprop=url|size|mime|mediatype|thumburl|extmetadata&iiextmetadatafilter=LicenseShortName|LicenseUrl|Artist&iiurlwidth=1440&format=json&maxlag=5"
    )
}

/// Parsea `query.pages` de Wikimedia Commons y devuelve enlaces HTTPS de descarga directa.
pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("wikimediacommons: {e}"))?;
    if let Some(err) = v["error"]["info"].as_str() {
        return Err(format!("wikimediacommons: {err}"));
    }
    let Some(pages) = v["query"]["pages"].as_object() else {
        // Sin resultados la API omite `query.pages`.
        return Ok(vec![]);
    };
    let mut hits = Vec::new();
    for page in pages.values() {
        let Some(info) = page["imageinfo"].as_array().and_then(|arr| arr.first()) else {
            continue;
        };
        let Some(url) = info["url"]
            .as_str()
            .map(str::trim)
            .filter(|u| SearchHit::es_descarga_directa_valida(u))
        else {
            continue;
        };
        let mime = info["mime"].as_str().unwrap_or("");
        // Los `.ogv` y muchos `.ogg` se declaran `application/ogg`: qué son lo dice `mediatype`.
        let ogg = |tipo| mime == "application/ogg" && info["mediatype"].as_str() == Some(tipo);
        let categoria = if mime.starts_with("image/") {
            Category::Recursos
        } else if mime.is_empty() || mime.starts_with("video/") || ogg("VIDEO") {
            Category::Movies
        } else if mime.starts_with("audio/") || ogg("AUDIO") {
            Category::Music
        } else {
            continue;
        };
        let raw_title = page["title"].as_str().unwrap_or("").trim();
        let title = raw_title
            .strip_prefix("File:")
            .unwrap_or(raw_title)
            .to_owned();
        if title.is_empty() {
            continue;
        }
        let source_url = info["descriptionurl"]
            .as_str()
            .filter(|u| es_url_http(u))
            .map(str::to_owned);
        let idioma = detectar(&title);
        let quality = Some(parse_quality(&title));
        let mut procedencia = de_quien_es(&info["extmetadata"]);
        if categoria == Category::Recursos {
            let muestra = info["thumburl"]
                .as_str()
                .filter(|u| crate::caratulas::admitida(u))
                .unwrap_or(url);
            procedencia.muestras.push(muestra.to_owned());
        } else if categoria == Category::Movies {
            procedencia.muestra_video = Some(url.to_owned());
        } else if categoria == Category::Music {
            procedencia.muestra_audio = Some(url.to_owned());
        }
        hits.push(SearchHit {
            title,
            source: SourceKind::WikimediaCommons,
            category: categoria,
            category_code: (!mime.is_empty()).then(|| mime.to_owned()),
            infohash: None,
            magnet: None,
            torrent_url: None,
            descarga_directa: Some(url.to_owned()),
            idioma,
            trackers: vec![],
            size: json_u64(&info["size"]),
            seeders: None,
            leechers: None,
            file_count: Some(1),
            grabs: None,
            added: None,
            imdb_id: None,
            sha256s: vec![],
            quality,
            source_url,
            private: false,
            trusted: Some(true),
            tambien_en: vec![],
            video: None,
            procedencia,
        });
    }
    Ok(hits)
}

/// Autor y licencia, de la página del archivo. Vienen con las etiquetas de la wiki, y pueden faltar.
fn de_quien_es(datos: &Value) -> Procedencia {
    const LARGO: usize = 120;
    let dice = |cual: &str| {
        let texto = crate::explorar::sin_html(datos[cual]["value"].as_str()?, LARGO);
        let junto = texto.split_whitespace().collect::<Vec<_>>().join(" ");
        (!junto.is_empty()).then_some(junto)
    };
    Procedencia {
        autor: dice("Artist"),
        licencia: dice("LicenseShortName"),
        licencia_url: dice("LicenseUrl").filter(|u| u.starts_with("https://")),
        ..Procedencia::default()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn consulta_pide_maxlag_y_codifica_lo_que_se_busca() {
        let ruta = ruta_busqueda("vídeo de volcán", Some(Category::Movies));
        assert!(ruta.contains("maxlag=5"));
        assert!(
            ruta.contains("extmetadata&iiextmetadatafilter=LicenseShortName|LicenseUrl|Artist&")
        );
        assert!(ruta.contains("gsrsearch=filetype%3Avideo%20v%C3%ADdeo%20de%20volc%C3%A1n"));
    }

    /// Como lo contesta Commons: el autor, dentro de sus etiquetas; la licencia, sin dirección si es de dominio público.
    #[test]
    fn dice_de_quien_es_y_con_que_licencia() {
        let de = |datos: &str| {
            let cuerpo = format!(
                r#"{{"query":{{"pages":{{"1":{{"title":"File:Tren.jpg","imageinfo":[{{"url":"https://upload.wikimedia.org/wikipedia/commons/a/a0/Tren.jpg","mime":"image/jpeg","extmetadata":{datos}}}]}}}}}}}}"#
            );
            parse(&cuerpo).expect("respuesta").remove(0).procedencia
        };
        let p = de(
            r#"{"Artist":{"value":"<div class=\"fn value\">\nAna Ría y <a href=\"https://commons.wikimedia.org/wiki/User:Leo\" title=\"User:Leo\">Leo</a></div>"},"LicenseShortName":{"value":"CC BY-SA 4.0"},"LicenseUrl":{"value":"https://creativecommons.org/licenses/by-sa/4.0"}}"#,
        );
        assert_eq!(p.autor.as_deref(), Some("Ana Ría y Leo"));
        assert_eq!(p.licencia.as_deref(), Some("CC BY-SA 4.0"));
        assert_eq!(
            p.licencia_url.as_deref(),
            Some("https://creativecommons.org/licenses/by-sa/4.0")
        );
        let p = de(
            r#"{"Artist":{"value":"<span><img src=\"x.png\"></span>"},"LicenseShortName":{"value":"Public domain","hidden":""}}"#,
        );
        assert_eq!((p.autor, p.licencia_url), (None, None));
        assert_eq!(p.licencia.as_deref(), Some("Public domain"));
        // Lo que no dice se queda sin decir.
        let p = de("{}");
        assert_eq!((p.autor, p.licencia), (None, None));
    }

    #[test]
    fn usa_la_miniatura_de_1440_y_reserva_el_original_para_descargar() {
        let hits = parse(
            r#"{"query":{"pages":{"42":{"title":"File:Mapa.jpg","imageinfo":[{"url":"https://upload.wikimedia.org/wikipedia/commons/a/a0/Mapa.jpg","thumburl":"https://upload.wikimedia.org/wikipedia/commons/thumb/a/a0/Mapa.jpg/1440px-Mapa.jpg","mime":"image/jpeg","mediatype":"BITMAP","size":4096,"descriptionurl":"https://commons.wikimedia.org/wiki/File:Mapa.jpg"}]}}}}"#,
        )
        .expect("respuesta de Commons");
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].procedencia.muestras,
            ["https://upload.wikimedia.org/wikipedia/commons/thumb/a/a0/Mapa.jpg/1440px-Mapa.jpg"]
        );
        assert_eq!(
            hits[0].descarga_directa.as_deref(),
            Some("https://upload.wikimedia.org/wikipedia/commons/a/a0/Mapa.jpg")
        );
    }
}
