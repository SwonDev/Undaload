//! Escaneos 3D de las colecciones del Smithsonian. La búsqueda devuelve archivos sueltos, varios
//! por objeto: se agrupan y se ofrece el mejor. Su documentación dice que todos forman parte de su
//! iniciativa de acceso abierto, que se publica como CC0. Son escaneos para ver, no se promete que
//! la malla sirva para nada más.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::category::{Category, Recurso};
use crate::hit::SearchHit;
use crate::magnet::encode_component;
use crate::source::SourceKind;

use super::comunes::{resultado, texto_json};

pub(crate) fn ruta_busqueda(texto: &str) -> String {
    format!(
        "/api/v1.0/content/file/search?q={}&rows=100",
        encode_component(texto)
    )
}

/// Cuánto se prefiere un archivo: primero GLB y, dentro, la calidad media antes que la enorme.
fn preferencia(contenido: &Value) -> Option<(u8, u8)> {
    let formato = match texto_json(&contenido["file_type"])? {
        "glb" => 0,
        "usdz" => 1,
        _ => return None,
    };
    let calidad = match texto_json(&contenido["quality"]).unwrap_or_default() {
        "Medium" => 0,
        "High" => 1,
        "Low" => 2,
        "AR" => 3,
        "Thumb" => return None,
        _ => 4,
    };
    Some((formato, calidad))
}

pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("smithsonian: {e}"))?;
    let Some(filas) = v["rows"].as_array() else {
        return Err("smithsonian: respuesta sin filas".to_owned());
    };
    let mut objetos: BTreeMap<&str, ((u8, u8), &str, &str)> = BTreeMap::new();
    let mut imagenes: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for fila in filas {
        let contenido = &fila["content"];
        if texto_json(&contenido["file_type"]) == Some("jpg")
            && let (Some(objeto), Some(imagen)) = (
                texto_json(&contenido["model_url"]),
                texto_json(&contenido["uri"]).filter(|u| {
                    u.starts_with("https://3d-api.si.edu/content/")
                        && SearchHit::es_descarga_directa_valida(u)
                        && u.len() <= 1_500
                }),
            )
        {
            let muestras = imagenes.entry(objeto).or_default();
            if muestras.len() < 12 && !muestras.iter().any(|muestra| muestra == imagen) {
                muestras.push(imagen.to_owned());
            }
            continue;
        }
        let (Some(objeto), Some(titulo), Some(orden), Some(url)) = (
            texto_json(&contenido["model_url"]),
            texto_json(&fila["title"]),
            preferencia(contenido),
            texto_json(&contenido["uri"]).filter(|u| {
                u.starts_with("https://3d-api.si.edu/") && SearchHit::es_descarga_directa_valida(u)
            }),
        ) else {
            continue;
        };
        let mejor = objetos.entry(objeto).or_insert((orden, titulo, url));
        if orden < mejor.0 {
            *mejor = (orden, titulo, url);
        }
    }
    Ok(objetos
        .into_iter()
        .map(|(objeto, ((formato, _), titulo, url))| {
            let formato = if formato == 0 { "GLB" } else { "USDZ" };
            let mut hit = resultado(
                SourceKind::Smithsonian,
                Category::Recursos,
                format!("{titulo} · escaneo 3D {formato}"),
            );
            hit.category_code = Some(Recurso::Modelo3d.id().to_owned());
            hit.descarga_directa = Some(url.to_owned());
            hit.file_count = Some(1);
            hit.procedencia.autor = Some("Smithsonian".to_owned());
            hit.procedencia.licencia = Some("CC0-1.0".to_owned());
            hit.procedencia.muestras = imagenes.remove(objeto).unwrap_or_default();
            hit
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conserva_la_foto_jpg_del_objeto_y_no_mezcla_otro_host() {
        let hits = parse(include_str!("../../tests/fixtures/smithsonian.json"))
            .expect("respuesta del Smithsonian");
        let mamut = hits
            .iter()
            .find(|hit| hit.title.starts_with("Mammoth skull"))
            .expect("modelo del mamut");
        assert_eq!(
            mamut.procedencia.muestras,
            ["https://3d-api.si.edu/content/document/3d_package:aaa/mamut-thumb.jpg"]
        );
        assert!(hits.iter().all(|hit| !hit.title.starts_with("Ajeno")));
    }
}
