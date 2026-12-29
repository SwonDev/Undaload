//! Zenodo: conjuntos de datos en abierto, con su licencia y el enlace directo a cada archivo.

use serde_json::Value;

use crate::category::Category;
use crate::hit::SearchHit;
use crate::magnet::encode_component;
use crate::source::SourceKind;

use super::comunes::{fecha, json_u64, resultado, texto_json};
use super::internet_archive::consulta_lucene;

/// Archivos que se ofrecen de cada registro, del mayor al menor; el resto están en su página.
const ARCHIVOS_POR_REGISTRO: usize = 3;

pub(crate) fn ruta_busqueda(texto: &str) -> String {
    // Su buscador entiende la sintaxis de Lucene: un paréntesis suelto lo haría fallar.
    let q = encode_component(&consulta_lucene(texto));
    // 25 es lo máximo que da sin identificarse.
    format!("/api/records?q={q}&type=dataset&size=25")
}

pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("zenodo: {e}"))?;
    let Some(registros) = v["hits"]["hits"].as_array() else {
        return Err("zenodo: respuesta sin hits".to_owned());
    };
    let mut hits = Vec::new();
    for registro in registros {
        let datos = &registro["metadata"];
        if datos["access_right"].as_str() != Some("open") {
            continue;
        }
        let (Some(id), Some(titulo)) = (json_u64(&registro["id"]), texto_json(&datos["title"]))
        else {
            continue;
        };
        let licencia = texto_json(&datos["license"]["id"]);
        let mut archivos: Vec<(&str, Option<u64>)> = registro["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| Some((texto_json(&a["key"])?, json_u64(&a["size"]))))
            .collect();
        let varios = archivos.len() > 1;
        archivos.sort_by_key(|(_, tamano)| std::cmp::Reverse(*tamano));
        for (nombre, tamano) in archivos.into_iter().take(ARCHIVOS_POR_REGISTRO) {
            let mut titulo = titulo.to_owned();
            if varios {
                titulo = format!("{titulo} — {nombre}");
            }
            if let Some(licencia) = licencia {
                titulo = format!("{titulo} · {licencia}");
            }
            let mut hit = resultado(SourceKind::Zenodo, Category::Otros, titulo);
            hit.category_code = licencia.map(str::to_owned);
            hit.procedencia.licencia = licencia.map(str::to_owned);
            hit.procedencia.autor = texto_json(&datos["creators"][0]["name"]).map(str::to_owned);
            hit.descarga_directa = Some(format!(
                "https://zenodo.org/records/{id}/files/{}?download=1",
                encode_component(nombre)
            ));
            hit.size = tamano;
            hit.file_count = Some(1);
            hit.added = datos["publication_date"].as_str().and_then(fecha);
            hit.source_url = Some(format!("https://zenodo.org/records/{id}"));
            hits.push(hit);
        }
    }
    Ok(hits)
}
