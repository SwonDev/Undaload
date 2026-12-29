//! OpenAlex: trabajos académicos en acceso abierto. El PDF solo se ofrece si la misma copia que lo
//! tiene declara una licencia abierta; si no, el resultado lleva a su página.

use serde_json::Value;

use crate::category::Category;
use crate::hit::SearchHit;
use crate::magnet::encode_component;
use crate::procedencia::doi;
use crate::source::SourceKind;

use super::comunes::{json_u64, resultado, texto_json};
use super::licencias;

pub(crate) fn ruta_busqueda(texto: &str) -> String {
    // En su filtro, la coma separa condiciones, la barra vertical alterna y la admiración niega.
    let limpio = texto.replace([',', '|', '!'], " ");
    let q = encode_component(limpio.trim());
    format!(
        "/works?filter=title.search:{q},open_access.is_oa:true&per-page=10&select=title,publication_year,doi,best_oa_location"
    )
}

pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("openalex: {e}"))?;
    let Some(trabajos) = v["results"].as_array() else {
        return Err("openalex: respuesta sin resultados".to_owned());
    };
    let mut hits = Vec::new();
    for trabajo in trabajos {
        let Some(nombre) = texto_json(&trabajo["title"]) else {
            continue;
        };
        let copia = &trabajo["best_oa_location"];
        let pagina = [&copia["landing_page_url"], &trabajo["doi"]]
            .into_iter()
            .filter_map(texto_json)
            .find(|u| u.starts_with("https://") || u.starts_with("http://"));
        let licencia = texto_json(&copia["license"]).and_then(licencias::abierta);
        let pdf =
            texto_json(&copia["pdf_url"]).filter(|u| SearchHit::es_descarga_directa_valida(u));
        if pagina.is_none() && (pdf.is_none() || licencia.is_none()) {
            continue;
        }
        let mut titulo = nombre.to_owned();
        if let Some(año) = json_u64(&trabajo["publication_year"]) {
            titulo = format!("{titulo} ({año})");
        }
        let libre = licencia.zip(pdf);
        let mut hit = resultado(SourceKind::OpenAlex, Category::Otros, titulo);
        hit.category_code = Some(match &libre {
            Some((licencia, _)) => format!("PDF · {licencia}"),
            None => "acceso abierto, en su web".to_owned(),
        });
        hit.source_url = pagina.map(str::to_owned);
        hit.procedencia.licencia = texto_json(&copia["license"]).map(str::to_owned);
        hit.procedencia.doi = texto_json(&trabajo["doi"]).and_then(doi);
        if let Some((_, pdf)) = libre {
            hit.descarga_directa = Some(pdf.to_owned());
            hit.file_count = Some(1);
        }
        hits.push(hit);
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_pdf_exige_licencia_abierta_en_la_misma_copia() {
        let cuerpo = r#"{"results":[
          {"title":"Con licencia","publication_year":2020,"best_oa_location":{"license":"cc-by","pdf_url":"https://ejemplo.org/a.pdf","landing_page_url":"https://ejemplo.org/a"}},
          {"title":"Sin licencia","doi":"https://doi.org/10.1/x","best_oa_location":{"license":null,"pdf_url":"https://ejemplo.org/b.pdf"}},
          {"title":"PDF sin cifrar","best_oa_location":{"license":"cc-by","pdf_url":"http://ejemplo.org/c.pdf","landing_page_url":"https://ejemplo.org/c"}},
          {"title":"Sin nada","best_oa_location":null}
        ]}"#;
        let hits = parse(cuerpo).expect("se entiende");
        let vistos: Vec<(&str, Option<&str>, bool)> = hits
            .iter()
            .map(|h| {
                (
                    h.title.as_str(),
                    h.category_code.as_deref(),
                    h.descarga_directa.is_some(),
                )
            })
            .collect();
        let web = Some("acceso abierto, en su web");
        assert_eq!(
            vistos,
            [
                ("Con licencia (2020)", Some("PDF · CC BY"), true),
                ("Sin licencia", web, false),
                ("PDF sin cifrar", web, false),
            ]
        );
        assert!(ruta_busqueda("a, b|c").contains("title.search:a%20"));
        use crate::adaptadores::cubre;
        assert!(cubre(SourceKind::OpenAlex, Some(Category::Otros)));
        assert!(!cubre(SourceKind::OpenAlex, None));
    }
}
