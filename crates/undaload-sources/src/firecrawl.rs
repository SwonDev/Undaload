//! Firecrawl, un servicio de otros que busca y lee webs. Solo ayuda si la persona lo enciende, y nunca hace falta: aquí está lo que se le pide
//! y cómo se lee lo que contesta. Sin cuenta ni clave, con un tope al día.

use serde_json::{Value, json};

use crate::leida::Leida;
use crate::propio::Sale;

/// A quién se le pregunta.
pub const ORIGEN: &str = "https://api.firecrawl.dev";
/// Sus condiciones: las acepta quien lo enciende.
pub const CONDICIONES: &str = "https://www.firecrawl.dev/terms-of-service";
const SALEN: usize = 8;

#[must_use]
pub fn donde_se_busca() -> String {
    format!("{ORIGEN}/v2/search")
}

#[must_use]
pub fn donde_se_lee() -> String {
    format!("{ORIGEN}/v2/scrape")
}

/// `idioma`, el de las palabras: «es».
#[must_use]
pub fn busca(que: &str, idioma: &str) -> String {
    let pais = match idioma {
        "es" => "ES",
        "zh" => "CN",
        _ => "US",
    };
    json!({ "query": que, "limit": SALEN, "country": pais }).to_string()
}

/// La página, en Markdown, sin que se quede con ella y sin sus maneras de pasar por los controles contra programas.
#[must_use]
pub fn lee(url: &str) -> String {
    json!({
        "url": url,
        "formats": ["markdown"],
        "onlyMainContent": true,
        "proxy": "basic",
        "storeInCache": false,
    })
    .to_string()
}

/// Lo que ha encontrado. Nada, si no contesta bien o se ha llegado al tope del día.
#[must_use]
pub fn salen(cuerpo: &[u8]) -> Vec<Sale> {
    let v: Value = serde_json::from_slice(cuerpo).unwrap_or_default();
    let una = |f: &Value| {
        let de = |campo: &str| f[campo].as_str().unwrap_or_default().trim().to_owned();
        let (direccion, titulo) = (de("url"), de("title"));
        let vale = direccion.starts_with("https://") || direccion.starts_with("http://");
        (vale && !titulo.is_empty()).then(|| Sale {
            direccion,
            titulo,
            resumen: de("description"),
        })
    };
    let filas = v["data"]["web"].as_array();
    filas
        .into_iter()
        .flatten()
        .filter_map(una)
        .take(SALEN)
        .collect()
}

#[must_use]
pub fn leida(cuerpo: &[u8]) -> Option<Leida> {
    let v: Value = serde_json::from_slice(cuerpo).ok()?;
    let texto = v["data"]["markdown"].as_str()?.trim();
    // Si a la página no la ha dejado entrar, trae el aviso en su lugar.
    let suyo = v["data"]["metadata"]["statusCode"].as_u64().unwrap_or(200);
    (!texto.is_empty() && suyo < 400).then(|| Leida {
        titulo: match &v["data"]["metadata"]["title"] {
            Value::Array(varios) => varios.first().and_then(Value::as_str),
            uno => uno.as_str(),
        }
        .unwrap_or_default()
        .to_owned(),
        texto: texto.to_owned(),
        ..Leida::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_contesta() {
        let hay = salen(
            br#"{"success":true,"data":{"web":[
            {"url":"https://museo.example/horario","title":"Horario","description":"De 10 a 20"},
            {"url":"javascript:alert(1)","title":"No"},
            {"url":"https://museo.example/sin-titulo"}]}}"#,
        );
        assert_eq!(hay.len(), 1);
        assert_eq!(hay[0].resumen, "De 10 a 20");
        assert!(salen(br#"{"success":false,"error":"Rate limit"}"#).is_empty());
        assert!(salen(b"<html>").is_empty());
    }

    #[test]
    fn una_pagina_que_no_le_ha_dejado_entrar_no_cuenta() {
        let con = |estado: u16| {
            let v = json!({"data": {"markdown": "# Horario", "metadata": {"title": "El museo", "statusCode": estado}}});
            leida(v.to_string().as_bytes())
        };
        assert_eq!(con(200).map(|l| l.titulo), Some("El museo".to_owned()));
        assert!(con(403).is_none());
    }

    #[test]
    fn ni_se_queda_con_la_pagina_ni_se_salta_un_control() {
        let v: Value = serde_json::from_str(&lee("https://museo.example/")).expect("json");
        assert_eq!(v["storeInCache"], false);
        assert_eq!(v["proxy"], "basic");
    }
}
