//! Los archivos de una ficha de DSpace 7 o posterior, el programa con el que publican lo suyo miles de universidades. Su
//! página la pinta un guion y no lleva los enlaces; su interfaz para programas, que va siempre en el mismo sitio, sí.

use reqwest::Url;
use serde_json::Value;

use super::plantilla::Pregunta;
use super::reconocer::Red;
use super::{el_mismo_en_varios_formatos, preferencia};

/// ¿La sirve ese programa?
fn lo_es(html: &str) -> bool {
    ["<ds-app", "ds-root", "dspace-angular", "content=\"DSpace"]
        .iter()
        .any(|s| html.contains(s))
}

async fn json(red: &impl Red, url: String) -> Option<Value> {
    let llega = red.pedir(Pregunta::a(url)).await.ok()?;
    (llega.respuesta.status == 200)
        .then(|| serde_json::from_slice(&llega.respuesta.body).ok())
        .flatten()
}

fn es_un_numero(uuid: &str) -> bool {
    uuid.len() == 36 && uuid.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// Qué se baja de la ficha que hay en `direccion`.
pub(super) async fn archivo(red: &impl Red, html: &str, direccion: &Url) -> Option<String> {
    if !lo_es(html) {
        return None;
    }
    let origen = direccion.origin().ascii_serialization();
    let tramos: Vec<&str> = direccion.path_segments()?.collect();
    let tras = |que: &str| {
        tramos
            .iter()
            .position(|t| *t == que)
            .map(|i| &tramos[i + 1..])
    };
    let uuid = match (tras("items"), tras("handle")) {
        // «/items/8f1c…», y también «/entities/publication/8f1c…».
        (Some([uuid, ..]), _) => (*uuid).to_owned(),
        (_, Some([quien, cual, ..])) => {
            let ficha = json(
                red,
                format!("{origen}/server/api/pid/find?id={quien}/{cual}"),
            )
            .await?;
            ficha.get("uuid")?.as_str()?.to_owned()
        }
        _ => tras("entities")?.get(1).map(|u| (*u).to_owned())?,
    };
    if !es_un_numero(&uuid) {
        return None;
    }
    let suyos = json(
        red,
        format!("{origen}/server/api/core/items/{uuid}/bundles?size=20&embed=bitstreams"),
    )
    .await?;
    let montones = suyos.pointer("/_embedded/bundles")?.as_array()?;
    // Los demás son la licencia, las miniaturas y el texto sacado para buscar.
    let suyo = montones.iter().find(|m| m["name"] == "ORIGINAL")?;
    let archivos: Vec<(&str, &str)> = suyo
        .pointer("/_embedded/bitstreams/_embedded/bitstreams")?
        .as_array()?
        .iter()
        .filter_map(|a| Some((a["name"].as_str()?, a["uuid"].as_str()?)))
        .filter(|(_, uuid)| es_un_numero(uuid))
        .collect();
    let nombres: Vec<String> = archivos
        .iter()
        .map(|(n, _)| format!("https://x.invalid/{}", crate::magnet::encode_component(n)))
        .collect();
    let refs: Vec<&str> = nombres.iter().map(String::as_str).collect();
    let elegido = el_mismo_en_varios_formatos(&refs)
        .and_then(|e| refs.iter().position(|r| *r == e))
        .or_else(|| (0..refs.len()).min_by_key(|i| preferencia(refs[*i])))?;
    Some(format!(
        "{origen}/server/api/core/bitstreams/{}/content",
        archivos[elegido].1
    ))
}
