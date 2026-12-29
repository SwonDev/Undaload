use std::collections::HashMap;

use serde_json::Value;

use crate::category::Category;
use crate::hit::SearchHit;
use crate::magnet::encode_component;
use crate::rank::{self, Cobertura};
use crate::source::SourceKind;

use super::{comunes, lenguas};

/// Banco Mundial: los indicadores del desarrollo mundial, en el idioma que se busca y con sus datos de todos los países
/// en CSV (CC BY 4.0, sin clave). La API no busca por texto: se pide la lista entera, de un megabyte, y
/// aquí se queda lo que lleva todo lo buscado.
///
/// Son dos listas: la que se enseña y otra con la que también se busca. Nadie sabe en cuál ha escrito la persona.
pub(crate) fn rutas() -> Vec<String> {
    let otra = if la_suya() == "en" { "es" } else { "en" };
    let de = |idioma| format!("/v2/{idioma}/indicator?format=json&source=2&per_page=2000");
    vec![de(la_suya()), de(otra)]
}

/// De los idiomas en los que lo publican, el que se busca; si no, el inglés.
fn la_suya() -> &'static str {
    match lenguas::codigo() {
        suya @ ("es" | "zh" | "fr" | "ar") => suya,
        _ => "en",
    }
}

pub(crate) fn parse(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    parse_bilingue(cuerpo, cuerpo, texto)
}

pub(crate) fn parse_bilingue(
    cuerpo: &str,
    cuerpo_en_otro: &str,
    texto: &str,
) -> Result<Vec<SearchHit>, String> {
    let suyos = indicadores(cuerpo)?;
    let en_otro = indicadores(cuerpo_en_otro)?;
    let buscadas = rank::palabras_clave(texto);
    if buscadas.is_empty() {
        return Ok(Vec::new());
    }
    let otro_por_id: HashMap<&str, &Value> = en_otro
        .iter()
        .filter_map(|indicador| comunes::texto_json(&indicador["id"]).map(|id| (id, indicador)))
        .collect();
    let mut hits = Vec::new();
    for indicador in &suyos {
        let (Some(nombre), Some(id)) = (
            comunes::texto_json(&indicador["name"]),
            comunes::texto_json(&indicador["id"]),
        ) else {
            continue;
        };
        let mut texto_completo = contenido(indicador);
        if let Some(otro) = otro_por_id.get(id) {
            texto_completo.push(' ');
            texto_completo.push_str(&contenido(otro));
        }
        if rank::cobertura(std::slice::from_ref(&buscadas), &texto_completo) != Cobertura::Toda {
            continue;
        }
        let mut hit = comunes::resultado(
            SourceKind::WorldBank,
            Category::Otros,
            format!("{nombre} · datos en CSV"),
        );
        let id = encode_component(id);
        hit.descarga_directa = Some(format!(
            "https://api.worldbank.org/v2/{}/indicator/{id}?downloadformat=csv",
            la_suya()
        ));
        let web = match la_suya() {
            "es" => "datos.bancomundial.org",
            "fr" => "donnees.banquemondiale.org",
            _ => "data.worldbank.org",
        };
        hit.source_url = Some(format!("https://{web}/indicator/{id}"));
        // Sus datos se reparten así, y piden que se diga de quién son.
        hit.procedencia.autor = Some("Banco Mundial".to_owned());
        hit.procedencia.licencia = Some("CC-BY-4.0".to_owned());
        hits.push(hit);
    }
    Ok(hits)
}

fn indicadores(cuerpo: &str) -> Result<Vec<Value>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("worldbank: {e}"))?;
    v.get(1)
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| "worldbank: respuesta sin indicadores".to_owned())
}

fn contenido(indicador: &Value) -> String {
    let mut contenido = comunes::texto_json(&indicador["name"])
        .unwrap_or_default()
        .to_owned();
    for campo in ["sourceNote", "sourceOrganization"] {
        if let Some(valor) = comunes::texto_json(&indicador[campo]) {
            contenido.push(' ');
            contenido.push_str(valor);
        }
    }
    if let Some(temas) = indicador["topics"].as_array() {
        for tema in temas {
            if let Some(valor) = comunes::texto_json(&tema["value"]) {
                contenido.push(' ');
                contenido.push_str(valor);
            }
        }
    }
    contenido
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTA_ES: &str = r#"[{"page":1,"pages":1,"per_page":"2000","total":5},[
        {"id":"SP.POP.TOTL","name":"Población, total"},
        {"id":"EG.ELC.ACCS.ZS","name":"Acceso a la electricidad (% de la población)"},
        {"id":"AG.CON.FERT.PT.ZS","name":"Consumo de fertilizantes (% de producción de fertilizantes)"},
        {"id":"EG.ELC.SOLAR.ZS","name":"Electricidad de fuentes solares"},
        {"id":"CC.CLIMATE","name":"Desarrollo resiliente al clima","sourceNote":"Adaptación y mitigación del cambio climático."}]]"#;

    const LISTA_EN: &str = r#"[{"page":1,"pages":1,"per_page":"2000","total":5},[
        {"id":"SP.POP.TOTL","name":"Population, total"},
        {"id":"EG.ELC.ACCS.ZS","name":"Access to electricity (% of population)"},
        {"id":"AG.CON.FERT.PT.ZS","name":"Fertilizer consumption (% of fertilizer production)"},
        {"id":"EG.ELC.SOLAR.ZS","name":"Solar energy electricity"},
        {"id":"CC.CLIMATE","name":"Climate change resilience"}]]"#;

    #[test]
    fn se_ensena_en_el_idioma_que_se_busca_y_se_busca_en_dos() {
        assert!(rutas()[0].starts_with("/v2/es/") && rutas()[1].starts_with("/v2/en/"));
        undaload_idioma::con(undaload_idioma::Idioma::Ingles, || {
            assert!(rutas()[0].starts_with("/v2/en/") && rutas()[1].starts_with("/v2/es/"));
            let hits = parse_bilingue(LISTA_EN, LISTA_ES, "poblacion").expect("lista");
            assert!(hits[0].title.starts_with("Population, total"));
            let suya = hits[0].source_url.as_deref();
            assert_eq!(
                suya,
                Some("https://data.worldbank.org/indicator/SP.POP.TOTL")
            );
        });
    }

    #[test]
    fn solo_sale_lo_que_lleva_lo_buscado_y_se_puede_bajar() {
        let titulos = |texto: &str| -> Vec<String> {
            parse(LISTA_ES, texto)
                .expect("lista")
                .into_iter()
                .map(|h| h.title)
                .collect()
        };
        assert_eq!(
            titulos("poblacion total"),
            ["Población, total · datos en CSV"]
        );
        assert_eq!(titulos("la población").len(), 2);
        assert!(titulos("metrópolis").is_empty());
        assert!(titulos("").is_empty());
        assert_eq!(
            titulos("solar"),
            ["Electricidad de fuentes solares · datos en CSV"]
        );
        let hit = &parse(LISTA_ES, "fertilizantes").expect("lista")[0];
        assert_eq!(hit.category, Category::Otros);
        assert_eq!(hit.procedencia.autor.as_deref(), Some("Banco Mundial"));
        assert_eq!(hit.procedencia.licencia.as_deref(), Some("CC-BY-4.0"));
        assert_eq!(
            hit.descarga_directa.as_deref(),
            Some("https://api.worldbank.org/v2/es/indicator/AG.CON.FERT.PT.ZS?downloadformat=csv")
        );
    }

    #[test]
    fn busca_cualquier_frase_en_los_dos_catalogos_y_muestra_el_nombre_espanol() {
        let titulos = |texto: &str| -> Vec<String> {
            parse_bilingue(LISTA_ES, LISTA_EN, texto)
                .expect("listas bilingües")
                .into_iter()
                .map(|h| h.title)
                .collect()
        };
        assert_eq!(
            titulos("solar energy electricity"),
            ["Electricidad de fuentes solares · datos en CSV"]
        );
        assert_eq!(
            titulos("climate change resilience"),
            ["Desarrollo resiliente al clima · datos en CSV"]
        );
        assert_eq!(
            titulos("fertilizer consumption"),
            ["Consumo de fertilizantes (% de producción de fertilizantes) · datos en CSV"]
        );
        assert!(titulos("").is_empty());
    }

    #[test]
    fn worldbank_vacio_y_corrupto() {
        assert!(parse("", "x").is_err());
        assert!(parse("{", "x").is_err());
        assert!(parse("[]", "x").is_err());
    }
}
