//! Texturas, materiales, HDRI y modelos de ambientCG, todos CC0. Cada uno se ofrece en varias
//! resoluciones: se baja la de 2K, que sirve para casi todo sin pesar cientos de megas.

use serde_json::Value;

use crate::caratulas::admitida;
use crate::category::{Category, Recurso};
use crate::hit::SearchHit;
use crate::magnet::encode_component;
use crate::rank;
use crate::source::SourceKind;

use super::comunes::{fecha, json_u64, resultado, texto_json};

pub(crate) fn ruta_busqueda(texto: &str) -> String {
    format!(
        "/api/v3/assets?q={}&limit=40&include=downloads,previews,thumbnails,tags,title,type,releaseDate",
        encode_component(&consulta(texto))
    )
}

/// ambientCG ya limita la búsqueda a materiales: sus palabras de categoría solo estrechan el tema.
fn consulta(texto: &str) -> String {
    let palabras = rank::palabras_clave(texto);
    let utiles: Vec<String> = palabras
        .iter()
        .filter(|palabra| {
            !matches!(
                palabra.as_str(),
                "pbr" | "material" | "materiales" | "textura" | "texturas" | "texture" | "textures"
            )
        })
        .map(|palabra| match palabra.as_str() {
            "madera" => "wood".to_owned(),
            _ => palabra.clone(),
        })
        .fold(Vec::new(), |mut unicas, palabra| {
            if !unicas.contains(&palabra) {
                unicas.push(palabra);
            }
            unicas
        });
    if utiles.is_empty() {
        palabras.join(" ")
    } else {
        utiles.join(" ")
    }
}

/// Los paquetes, del que mejor sirve al que menos.
const RESOLUCIONES: [&str; 4] = ["2K-JPG", "2K", "1K-JPG", "1K"];

pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("ambientcg: {e}"))?;
    let Some(materiales) = v["assets"].as_array() else {
        return Err("ambientcg: respuesta sin materiales".to_owned());
    };
    Ok(materiales.iter().filter_map(uno).collect())
}

fn uno(material: &Value) -> Option<SearchHit> {
    let id = texto_json(&material["id"])?;
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    let nombre = texto_json(&material["title"]).unwrap_or(id);
    let clase = match texto_json(&material["type"])?.to_ascii_lowercase().as_str() {
        "hdri" => Recurso::Hdri,
        "model" | "3d-model" | "3dmodel" => Recurso::Modelo3d,
        _ => Recurso::Textura,
    };
    let paquetes: Vec<&Value> = material["downloads"].as_array()?.iter().collect();
    let paquete = RESOLUCIONES
        .iter()
        .find_map(|r| {
            paquetes
                .iter()
                .find(|p| p["attributes"].as_str() == Some(r))
        })
        .or_else(|| paquetes.first())?;
    let url =
        texto_json(&paquete["url"]).filter(|u| u.starts_with("https://ambientcg.com/get?file="))?;
    let resolucion = texto_json(&paquete["attributes"]).unwrap_or("zip");
    let mut hit = resultado(
        SourceKind::AmbientCg,
        Category::Recursos,
        format!("{nombre} · {resolucion}"),
    );
    hit.category_code = Some(clase.id().to_owned());
    hit.descarga_directa = Some(url.to_owned());
    hit.size = json_u64(&paquete["size"]);
    hit.file_count = Some(1);
    hit.added = material["releaseDate"].as_str().and_then(fecha);
    hit.source_url = Some(format!("https://ambientcg.com/a/{id}"));
    hit.procedencia.autor = Some("ambientCG".to_owned());
    hit.procedencia.licencia = Some("CC0-1.0".to_owned());
    hit.procedencia.miniatura = texto_json(&material["thumbnails"]["256-JPG-FFFFFF"])
        .filter(|u| admitida(u))
        .map(str::to_owned);
    // La misma pieza en cuatro tamaños: basta la mayor que haya.
    hit.procedencia.muestras = ["2048-PNG", "1024-PNG", "2048-JPG-FFFFFF", "1024-JPG-FFFFFF"]
        .into_iter()
        .filter_map(|tamano| texto_json(&material["thumbnails"][tamano]))
        .filter(|url| admitida(url))
        .take(1)
        .map(str::to_owned)
        .collect();
    Some(hit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v3_usa_descargas_y_vista_de_la_respuesta_guardada() {
        let body = include_str!("../../tests/fixtures/ambientcg-v3-wood.json");
        let hits = parse(body).expect("respuesta v3");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].title, "Wood 099 · 2K-JPG");
        assert!(
            hits[0]
                .descarga_directa
                .as_deref()
                .is_some_and(|url| url.contains("Wood099_2K-JPG.zip"))
        );
        assert_eq!(hits[0].procedencia.licencia.as_deref(), Some("CC0-1.0"));
        assert_eq!(
            ruta_busqueda("madera"),
            "/api/v3/assets?q=wood&limit=40&include=downloads,previews,thumbnails,tags,title,type,releaseDate"
        );
        for texto in ["textura de madera", "wood texture", "PBR wood"] {
            assert!(ruta_busqueda(texto).starts_with("/api/v3/assets?q=wood&"));
        }
    }
}
