//! datos.gob.es: el catálogo de datos públicos. Solo con una licencia abierta a la vista se ofrece
//! el archivo; si no, el resultado lleva a su ficha.

use serde_json::Value;

use crate::category::Category;
use crate::hit::SearchHit;
use crate::magnet::encode_component;
use crate::source::SourceKind;

use super::comunes::{fecha, json_u64, resultado, texto_json};
use super::licencias;

/// Formatos que son un archivo de datos, del más útil al menos; con lo que aparece en su campo.
const FORMATOS: [(&str, &[&str]); 7] = [
    ("CSV", &["csv"]),
    ("XLSX", &["xlsx", "spreadsheetml"]),
    ("ODS", &["ods", "opendocument.spreadsheet"]),
    ("JSON", &["json"]),
    ("XML", &["xml"]),
    ("ZIP", &["zip"]),
    ("PDF", &["pdf"]),
];

pub(crate) fn ruta_busqueda(texto: &str) -> String {
    // El texto va dentro de la ruta: una barra la partiría.
    let q = encode_component(&texto.trim().replace('/', " "));
    format!("/apidata/catalog/dataset/title/{q}.json?_pageSize=20&_page=0")
}

/// Sus campos vienen sueltos o en lista según cuántos valores tengan.
fn lista(valor: &Value) -> Vec<&Value> {
    match valor {
        Value::Array(varios) => varios.iter().collect(),
        Value::Null => Vec::new(),
        uno => vec![uno],
    }
}

/// El título en castellano; si no lo hay, el primero.
fn titulo(valor: &Value) -> Option<&str> {
    let todos = lista(valor);
    todos
        .iter()
        .find(|v| v["_lang"].as_str() == Some("es"))
        .or(todos.first())
        .and_then(|v| texto_json(&v["_value"]).or_else(|| texto_json(v)))
}

/// El archivo más útil de un conjunto: su formato, su dirección y su tamaño.
fn archivo(distribuciones: &Value) -> Option<(&'static str, &str, Option<u64>)> {
    let todas = lista(distribuciones);
    FORMATOS.iter().find_map(|(nombre, marcas)| {
        todas.iter().find_map(|d| {
            let formato = texto_json(&d["format"])
                .or_else(|| texto_json(&d["format"]["value"]))?
                .to_ascii_lowercase();
            let tipo = formato.rsplit('/').next()?;
            if !marcas.iter().any(|m| tipo == *m || tipo.ends_with(m)) {
                return None;
            }
            let url = lista(&d["accessURL"])
                .into_iter()
                .filter_map(texto_json)
                .find(|u| SearchHit::es_descarga_directa_valida(u))?;
            Some((*nombre, url, json_u64(&d["byteSize"])))
        })
    })
}

pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("datos.gob.es: {e}"))?;
    let Some(conjuntos) = v["result"]["items"].as_array() else {
        return Err("datos.gob.es: respuesta sin conjuntos".to_owned());
    };
    let mut hits = Vec::new();
    for conjunto in conjuntos {
        let (Some(nombre), Some(ficha)) =
            (titulo(&conjunto["title"]), texto_json(&conjunto["_about"]))
        else {
            continue;
        };
        if !ficha.starts_with("https://datos.gob.es/") {
            continue;
        }
        let licencia = lista(&conjunto["license"])
            .into_iter()
            .filter_map(texto_json)
            .find_map(licencias::abierta);
        let libre = licencia.as_deref().zip(archivo(&conjunto["distribution"]));
        let condiciones = match &libre {
            Some((licencia, (formato, ..))) => format!("{formato} · {licencia}"),
            None => "en su web".to_owned(),
        };
        let mut hit = resultado(SourceKind::DatosGob, Category::Otros, nombre.to_owned());
        hit.category_code = Some(condiciones);
        hit.procedencia.licencia.clone_from(&licencia);
        // Hay que decir de cuándo son los datos, si consta.
        hit.added = texto_json(&conjunto["modified"]).and_then(fecha);
        hit.source_url = Some(ficha.to_owned());
        if let Some((_, (_, url, tamano))) = libre {
            hit.descarga_directa = Some(url.to_owned());
            hit.size = tamano;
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
    fn solo_se_descarga_con_licencia_abierta_y_archivo_de_datos() {
        let cuerpo = r#"{"result":{"items":[
          {"_about":"https://datos.gob.es/catalogo/a","modified":"2026-03-01T00:00:00Z","title":[{"_value":"Air","_lang":"en"},{"_value":"Aire","_lang":"es"}],
           "license":"http://publications.europa.eu/resource/authority/licence/CC_BY_4_0",
           "distribution":[
             {"accessURL":"https://ejemplo.org/pagina","format":{"value":"text/html"}},
             {"accessURL":"http://ejemplo.org/a.csv","format":{"value":"text/csv"}},
             {"accessURL":["https://ejemplo.org/a.json"],"format":"http://publications.europa.eu/resource/authority/file-type/JSON","byteSize":"42"}]},
          {"_about":"https://datos.gob.es/catalogo/b","title":{"_value":"Sin licencia","_lang":"es"},
           "distribution":{"accessURL":"https://ejemplo.org/b.csv","format":{"value":"text/csv"}}},
          {"_about":"https://otro.example/c","title":"Fuera","distribution":[]}
        ]}}"#;
        let hits = parse(cuerpo).expect("se entiende");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].title, "Aire");
        assert_eq!(hits[0].category_code.as_deref(), Some("JSON · CC BY"));
        assert_eq!(
            hits[0].descarga_directa.as_deref(),
            Some("https://ejemplo.org/a.json")
        );
        assert_eq!(hits[0].size, Some(42));
        assert_eq!(hits[0].added, Some(1_772_323_200));
        assert_eq!(hits[1].title, "Sin licencia");
        assert_eq!(hits[1].category_code.as_deref(), Some("en su web"));
        assert_eq!(hits[1].descarga_directa, None);
        assert_eq!(
            hits[1].source_url.as_deref(),
            Some("https://datos.gob.es/catalogo/b")
        );
        assert!(parse("{}").is_err());
    }
}
