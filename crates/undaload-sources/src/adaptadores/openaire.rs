//! Tesis y artículos en acceso abierto de OpenAIRE, que reúne repositorios de universidades. Casi
//! siempre da la ficha del repositorio: solo se descarga lo que es un PDF y declara una licencia.

use serde_json::Value;

use crate::category::Category;
use crate::hit::SearchHit;
use crate::magnet::encode_component;
use crate::procedencia::{doi, uso};
use crate::source::SourceKind;

use super::comunes::{fecha, resultado, texto_json};

pub(crate) fn ruta_busqueda(texto: &str) -> String {
    format!(
        "/search/publications?keywords={}&OA=true&format=json&size=20",
        encode_component(texto)
    )
}

/// Su JSON viene de un XML: lo que puede repetirse llega suelto o en lista.
fn todos(valor: &Value) -> Vec<&Value> {
    match valor {
        Value::Array(lista) => lista.iter().collect(),
        Value::Null => Vec::new(),
        uno => vec![uno],
    }
}

fn texto_de(valor: &Value) -> Option<&str> {
    texto_json(&valor["$"])
}

pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("openaire: {e}"))?;
    let respuesta = &v["response"];
    if respuesta["header"].is_null() {
        return Err("openaire: respuesta inesperada".to_owned());
    }
    Ok(todos(&respuesta["results"]["result"])
        .into_iter()
        .filter_map(|r| uno(&r["metadata"]["oaf:entity"]["oaf:result"]))
        .collect())
}

fn uno(obra: &Value) -> Option<SearchHit> {
    let titulos = todos(&obra["title"]);
    let titulo = titulos
        .iter()
        .find(|t| t["@classid"].as_str() == Some("main title"))
        .or_else(|| titulos.first())
        .and_then(|t| texto_de(t))?;
    let autores: Vec<&str> = todos(&obra["creator"])
        .into_iter()
        .filter_map(texto_de)
        .collect();
    let copias = todos(&obra["children"]["instance"]);
    let direcciones: Vec<(&str, Option<&str>)> = copias
        .iter()
        .flat_map(|c| {
            let licencia = texto_de(&c["license"]);
            todos(&c["webresource"])
                .into_iter()
                .filter_map(move |w| Some((texto_de(&w["url"])?, licencia)))
        })
        .filter(|(u, _)| u.starts_with("https://") || u.starts_with("http://"))
        .collect();
    let pdf = direcciones.iter().find(|(u, licencia)| {
        u.to_ascii_lowercase().ends_with(".pdf")
            && SearchHit::es_descarga_directa_valida(u)
            && uso(*licencia).permite()
    });
    let pagina = direcciones.first().map(|(u, _)| *u)?;
    let año = texto_de(&obra["dateofacceptance"]).and_then(|f| f.get(..4));
    let titulo = match año {
        Some(año) => format!("{titulo} ({año})"),
        None => titulo.to_owned(),
    };
    let mut hit = resultado(SourceKind::OpenAire, Category::Otros, titulo);
    hit.source_url = Some(pagina.to_owned());
    if let Some((url, _)) = pdf {
        hit.descarga_directa = Some((*url).to_owned());
        hit.file_count = Some(1);
    }
    hit.added = texto_de(&obra["dateofacceptance"]).and_then(fecha);
    hit.procedencia.autor = (!autores.is_empty()).then(|| {
        let mut dicho = autores
            .iter()
            .take(3)
            .copied()
            .collect::<Vec<_>>()
            .join("; ");
        if autores.len() > 3 {
            dicho.push_str(" y más");
        }
        dicho
    });
    hit.procedencia.licencia = pdf
        .and_then(|(_, l)| *l)
        .or_else(|| copias.iter().find_map(|c| texto_de(&c["license"])))
        .map(str::to_owned);
    hit.procedencia.doi = todos(&obra["pid"])
        .into_iter()
        .filter(|p| p["@classid"].as_str() == Some("doi"))
        .find_map(|p| texto_de(p).and_then(doi));
    Some(hit)
}
