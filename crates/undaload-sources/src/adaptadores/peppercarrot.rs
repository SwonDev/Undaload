use serde_json::Value;

use crate::category::Category;
use crate::hit::SearchHit;
use crate::idioma::Idioma;
use crate::rank::{self, Cobertura};
use crate::source::SourceKind;

use super::{comunes, lenguas};

/// Con qué se puede buscar además de por el nombre del episodio.
const DE_QUE_VA: &str = "Pepper Carrot Pimienta Zanahoria cómic comic David Revoy";

/// Pepper&Carrot, el cómic libre de David Revoy (CC BY 4.0). Cada página es una imagen numerada: la app
/// las junta por episodio y las baja todas de una vez. En el idioma que se busca si el episodio está traducido; si no, en inglés.
pub(crate) fn parse(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    /// Más páginas que estas no tiene ningún episodio: un número disparatado no llena la lista.
    const PAGINAS: u64 = 60;
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("peppercarrot: {e}"))?;
    let episodios = v
        .as_array()
        .ok_or("peppercarrot: respuesta sin episodios")?;
    let buscado = [rank::palabras_clave(texto)];
    if buscado[0].is_empty() {
        return Ok(vec![]);
    }
    let mut hits = Vec::new();
    for episodio in episodios {
        let Some((carpeta, numero, nombre)) =
            comunes::texto_json(&episodio["name"]).and_then(partes)
        else {
            continue;
        };
        if rank::cobertura(&buscado, &format!("{DE_QUE_VA} {nombre}")) != Cobertura::Toda {
            continue;
        }
        // El chino lo llaman «cn».
        let suyo = match lenguas::codigo() {
            "zh" => "cn",
            otro => otro,
        };
        let traducido = episodio["translated_languages"]
            .as_array()
            .is_some_and(|l| l.iter().any(|i| i == suyo));
        let (idioma, (en, lengua)) = if traducido {
            (suyo, lenguas::de_codigo(lenguas::codigo()))
        } else {
            ("en", (Idioma::Ingles, None))
        };
        let paginas = comunes::json_u64(&episodio["total_pages"])
            .unwrap_or(0)
            .min(PAGINAS);
        // La cero es la cabecera, con el título.
        for pagina in 0..=paginas {
            let mut hit = comunes::resultado(
                SourceKind::PepperCarrot,
                Category::Libros,
                format!("Pepper&Carrot {numero} {nombre}-{pagina:02}.jpg"),
            );
            hit.idioma = en;
            hit.procedencia.lengua = lengua;
            hit.file_count = Some(1);
            hit.descarga_directa = Some(format!(
                "https://www.peppercarrot.com/0_sources/{carpeta}/hi-res/{idioma}_Pepper-and-Carrot_by-David-Revoy_E{numero}P{pagina:02}.jpg"
            ));
            if paginas > 0 {
                hit.procedencia.muestras = (0..=paginas.min(3))
                    .map(|numero_pagina| {
                        format!(
                            "https://www.peppercarrot.com/0_sources/{carpeta}/hi-res/{idioma}_Pepper-and-Carrot_by-David-Revoy_E{numero}P{numero_pagina:02}.jpg"
                        )
                    })
                    .collect();
            }
            hit.source_url = Some(format!(
                "https://www.peppercarrot.com/{idioma}/webcomic/{carpeta}.html"
            ));
            // Todo el cómic se publica así.
            hit.procedencia.autor = Some("David Revoy".to_owned());
            hit.procedencia.licencia = Some("CC-BY-4.0".to_owned());
            hits.push(hit);
        }
    }
    Ok(hits)
}

/// La carpeta, el número y el nombre de «ep01_Potion-of-Flight».
fn partes(carpeta: &str) -> Option<(&str, &str, String)> {
    let (numero, nombre) = carpeta.strip_prefix("ep")?.split_once('_')?;
    let limpio = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    };
    (numero.bytes().all(|b| b.is_ascii_digit()) && !numero.is_empty() && limpio(nombre))
        .then(|| (carpeta, numero, nombre.replace(['-', '_'], " ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTA: &str = r#"[
        {"name":"ep01_Potion-of-Flight","total_pages":4,"translated_languages":["en","es"]},
        {"name":"ep02_Rainbow-potions","total_pages":6,"translated_languages":["en"]},
        {"name":"../fuera","total_pages":6,"translated_languages":["es"]}]"#;

    #[test]
    fn cada_episodio_va_en_el_idioma_que_se_busca_si_esta_traducido() {
        let cuerpo = r#"[{"name":"ep01_Potion-of-Flight","total_pages":1,"translated_languages":["en","es","cn"]},
            {"name":"ep02_Rainbow-potions","total_pages":1,"translated_languages":["en"]}]"#;
        for (app, van) in [
            (undaload_idioma::Idioma::Espanol, ["/es_", "/en_"]),
            (undaload_idioma::Idioma::Ingles, ["/en_", "/en_"]),
            (undaload_idioma::Idioma::Chino, ["/cn_", "/en_"]),
        ] {
            let hits = undaload_idioma::con(app, || parse(cuerpo, "pepper").expect("se lee"));
            for (n, va) in van.into_iter().enumerate() {
                let suya = hits[n * 2].descarga_directa.as_deref().expect("se baja");
                assert!(suya.contains(va), "{app:?}: {suya}");
            }
        }
    }

    #[test]
    fn cada_episodio_es_una_serie_de_paginas_que_se_bajan() {
        let hits = parse(LISTA, "pepper carrot").expect("lista");
        assert_eq!(hits.len(), 5 + 7);
        assert_eq!(hits[1].title, "Pepper&Carrot 01 Potion of Flight-01.jpg");
        assert_eq!(
            hits[0].procedencia.muestras,
            [
                "https://www.peppercarrot.com/0_sources/ep01_Potion-of-Flight/hi-res/es_Pepper-and-Carrot_by-David-Revoy_E01P00.jpg",
                "https://www.peppercarrot.com/0_sources/ep01_Potion-of-Flight/hi-res/es_Pepper-and-Carrot_by-David-Revoy_E01P01.jpg",
                "https://www.peppercarrot.com/0_sources/ep01_Potion-of-Flight/hi-res/es_Pepper-and-Carrot_by-David-Revoy_E01P02.jpg",
                "https://www.peppercarrot.com/0_sources/ep01_Potion-of-Flight/hi-res/es_Pepper-and-Carrot_by-David-Revoy_E01P03.jpg",
            ]
        );
        assert_eq!(hits[1].idioma, Idioma::Castellano);
        assert_eq!(
            hits[1].descarga_directa.as_deref(),
            Some(
                "https://www.peppercarrot.com/0_sources/ep01_Potion-of-Flight/hi-res/es_Pepper-and-Carrot_by-David-Revoy_E01P01.jpg"
            )
        );
        assert_eq!(hits[5].idioma, Idioma::Ingles);
        // La app las reconoce como una serie por episodio.
        let series: std::collections::BTreeSet<_> = hits
            .iter()
            .map(|h| crate::obra::serie_de_fotos(&h.title).expect("serie"))
            .collect();
        assert_eq!(series.len(), 2, "{series:?}");
        assert_eq!(parse(LISTA, "rainbow potions").expect("lista").len(), 7);
        assert!(parse(LISTA, "metrópolis").expect("lista").is_empty());
    }

    #[test]
    fn peppercarrot_vacio_y_corrupto() {
        assert!(parse("", "x").is_err());
        assert!(parse("{}", "x").is_err());
    }
}
