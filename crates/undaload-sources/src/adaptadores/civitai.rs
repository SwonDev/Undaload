use serde_json::Value;

use crate::category::Category;
use crate::hit::SearchHit;
use crate::source::SourceKind;

use super::comunes;
use crate::explorar::civitai as explorar;

/// Las que se enseñan de cada modelo: las primeras son las nuevas.
const VERSIONES: usize = 3;

/// Civitai: modelos de IA (checkpoints, LoRA, VAE…). JSON `/api/v1/models?query=<q>&limit=N`
/// con los `modelVersions[]` de cada modelo en línea; cada versión es una descarga propia
/// (`/api/download/models/{versionId}`), así que hay un resultado por cada una de las últimas. Modelos.
/// Lo que marca para adultos sale marcado, y quien pregunta decide si cabe ([`super::civitai_entero`]). Fuera, sin
/// excepción, lo que marca como de menores o de personas reales, lo que tiene bloqueado y lo que para nuestro filtro.
pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("civitai: {e}"))?;
    let Some(items) = v["items"].as_array() else {
        return Err("civitai: respuesta sin items".to_owned());
    };
    let mut hits = Vec::new();
    for item in items {
        if explorar::no_sale(item) {
            continue;
        }
        let adulta = item["nsfw"].as_bool() == Some(true);
        let Some(nombre) = comunes::texto_json(&item["name"]) else {
            continue;
        };
        let tipo = comunes::texto_json(&item["type"]);
        let pagina = item["id"]
            .as_u64()
            .map(|id| format!("https://civitai.com/models/{id}"));
        let Some(versions) = item["modelVersions"].as_array() else {
            continue;
        };
        for version in versions
            .iter()
            .filter(|v| !explorar::bloqueado(v))
            .take(VERSIONES)
        {
            let titulo = match comunes::texto_json(&version["name"]) {
                Some(cual) => format!("{nombre} · {cual}"),
                None => nombre.to_owned(),
            };
            let mut hit = comunes::resultado(SourceKind::Civitai, Category::Modelos, titulo);
            hit.category_code = tipo.map(str::to_owned);
            hit.procedencia.adulta = adulta;
            hit.procedencia.autor =
                comunes::texto_json(&item["creator"]["username"]).map(str::to_owned);
            hit.procedencia.licencia = crate::explorar::licencia::en_corto(item).map(str::to_owned);
            hit.procedencia.licencia_url = hit.procedencia.licencia.as_ref().and(pagina.clone());
            hit.descarga_directa = version["downloadUrl"]
                .as_str()
                .filter(|u| crate::net::client::es_url_http(u))
                .map(str::to_owned);
            hit.file_count = version["files"]
                .as_array()
                .map(|archivos| archivos.len() as u64);
            hit.size = taman_de_archivos(version["files"].as_array());
            hit.grabs = comunes::json_u64(&version["stats"]["downloadCount"]);
            hit.added = version["publishedAt"].as_str().and_then(comunes::fecha);
            hit.source_url = pagina.clone();
            if let Some(archivos) = version["files"].as_array() {
                for archivo in archivos {
                    if let Some(huella) = archivo["hashes"]["SHA256"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                    {
                        hit.sha256s.push(huella.to_owned());
                    }
                }
            }
            hits.push(hit);
        }
    }
    Ok(hits)
}

/// Tamaño en bytes de los archivos de una versión: suma de `sizeKB` (KiB con fracción) de cada
/// archivo. `None` si la versión no trae archivos.
fn taman_de_archivos(archivos: Option<&Vec<Value>>) -> Option<u64> {
    let archivos = archivos?;
    let mut total: u64 = 0;
    let mut alguno = false;
    for archivo in archivos {
        if let Some(kib) = archivo["sizeKB"]
            .as_f64()
            .filter(|v| v.is_finite() && *v >= 0.0)
        {
            total += (kib * 1024.0).round() as u64;
            alguno = true;
        }
    }
    alguno.then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/civitai_busqueda_witch.json");

    #[test]
    fn civitai_un_resultado_por_version_con_descarga_y_huella() {
        let hits = parse(FIXTURE).expect("civitai");
        // De las cinco versiones, las tres últimas de cada modelo.
        assert_eq!(hits.len(), 4);
        let hit = &hits[0];
        assert_eq!(hit.title, "魔女コス/witch cos(XL,ill,pony)");
        assert_eq!(hit.source, SourceKind::Civitai);
        assert_eq!(hit.category, Category::Modelos);
        assert_eq!(hit.category_code.as_deref(), Some("LORA"));
        assert_eq!(
            hit.descarga_directa.as_deref(),
            Some("https://civitai.com/api/download/models/2025370")
        );
        assert_eq!(hit.size, Some(64_079_368));
        assert_eq!(hit.file_count, Some(1));
        assert_eq!(hit.grabs, Some(1050));
        assert_eq!(hit.added, Some(1_752_911_116));
        assert_eq!(
            hit.source_url.as_deref(),
            Some("https://civitai.com/models/512070")
        );
        assert_eq!(
            hit.sha256s,
            vec!["E284C0255DA349FB335BA0DAE054C1B7F247E1A4717242DCA7CDEB4EF1B440C4"]
        );
    }

    #[test]
    fn civitai_no_da_lo_que_marca_como_de_menores_ni_de_personas_y_dice_lo_que_es_de_adultos() {
        let modelo = |marca: &str| {
            format!(
                r#"{{"items":[{{"id":1,"name":"X",{marca}"modelVersions":[{{"name":"v2","downloadUrl":"https://civitai.com/api/download/models/1"}}]}}]}}"#
            )
        };
        let uno = &parse(&modelo("")).expect("uno")[0];
        assert!(uno.title == "X · v2" && !uno.procedencia.adulta);
        let suyo = &parse(&modelo("\"nsfw\":true,\"nsfwLevel\":31,")).expect("uno")[0];
        assert!(suyo.procedencia.adulta && suyo.category == Category::Modelos);
        // Con lo de adultos y sin ello, y aunque lo marque de las dos maneras a la vez.
        let vetada = crate::explorar::pruebas::vetada();
        for marca in [
            "\"minor\":true,",
            "\"poi\":true,",
            "\"nsfwLevel\":32,",
            "\"nsfwLevel\":63,",
            &format!("\"tags\":[\"{vetada}\"],"),
        ] {
            for adultos in ["", "\"nsfw\":true,"] {
                let cuerpo = modelo(&format!("{marca}{adultos}"));
                assert!(parse(&cuerpo).expect("nada").is_empty(), "{adultos}");
            }
        }
    }

    #[test]
    fn civitai_dice_lo_que_deja_hacer_cada_autor() {
        let hits = parse(
            r#"{"items":[{"id":1,"name":"X","allowCommercialUse":"{Image}","allowNoCredit":false,"modelVersions":[{"name":"v2"}]}]}"#,
        )
        .expect("uno");
        let suya = &hits[0].procedencia;
        assert_eq!(
            suya.licencia.as_deref(),
            Some("Se venden las imágenes, no el modelo, citando a su autor")
        );
        assert_eq!(
            suya.licencia_url.as_deref(),
            Some("https://civitai.com/models/1")
        );
    }

    #[test]
    fn civitai_vacio_y_corrupto() {
        assert!(parse("").is_err());
        assert!(parse("{").is_err());
        assert!(parse("<html></html>").is_err());
    }
}
