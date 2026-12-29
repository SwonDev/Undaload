//! Wikisource, la del idioma que toque ([`super::lenguas`]): búsqueda por la API de `MediaWiki`. De cada libro se abre su página, donde se lee y se baja en
//! EPUB: quien lo prepara, `ws-export`, pide en su `robots.txt` que no se lo pidan los programas.

use serde_json::Value;

use crate::category::Category;
use crate::hit::SearchHit;
use crate::magnet::encode_component;
use crate::source::SourceKind;

use super::comunes::{recortado, resultado, texto_json};
use super::lenguas;

pub(crate) fn ruta_busqueda(texto: &str) -> String {
    let q = encode_component(recortado(texto, 280));
    format!(
        "/w/api.php?action=query&list=search&srsearch={q}&srnamespace=0&srlimit=50&format=json&maxlag=5"
    )
}

/// La china guarda también miles de sentencias, que no son libros y nombran a gente corriente.
const DE_UN_JUZGADO: [&str; 4] = ["判决书", "判決書", "裁定书", "裁定書"];

/// Lo que ha contestado `web`, que es `https://es.wikisource.org` o la de otro idioma.
pub(crate) fn parse(cuerpo: &str, web: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("wikisource: {e}"))?;
    if let Some(err) = v["error"]["info"].as_str() {
        return Err(format!("wikisource: {err}"));
    }
    let Some(paginas) = v["query"]["search"].as_array() else {
        return Err("wikisource: respuesta sin query.search".to_owned());
    };
    let codigo = web
        .trim_start_matches("https://")
        .split('.')
        .next()
        .unwrap_or_default();
    let (idioma, lengua) = lenguas::de_codigo(codigo);
    let mut hits = Vec::new();
    for pagina in paginas {
        // Las subpáginas son capítulos sueltos; el libro entero es la página principal.
        let Some(titulo) = texto_json(&pagina["title"])
            .filter(|t| !t.contains('/') && !DE_UN_JUZGADO.iter().any(|d| t.ends_with(d)))
        else {
            continue;
        };
        let nombre = encode_component(&titulo.replace(' ', "_"));
        let mut hit = resultado(SourceKind::Wikisource, Category::Libros, titulo.to_owned());
        // La que declara el sitio para sus textos.
        hit.procedencia.licencia = Some("CC-BY-SA-4.0".to_owned());
        hit.procedencia.lengua = lengua;
        hit.idioma = idioma;
        hit.source_url = Some(format!("{web}/wiki/{nombre}"));
        hit.trusted = Some(true);
        hits.push(hit);
    }
    Ok(hits)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cada_uno_enlaza_a_la_web_de_su_idioma() {
        use undaload_idioma::Idioma as De;

        use super::super::{bases, parsear};
        use crate::idioma::Idioma;
        let cuerpo = r#"{"query":{"search":[{"title":"紅樓夢"},{"title":"紅樓夢/第一回"},{"title":"甲公司合同纠纷民事一审民事判决书"},{"title":"Dream"}]}}"#;
        for (app, web, idioma, lengua) in [
            (
                De::Espanol,
                "https://es.wikisource.org",
                Idioma::Castellano,
                None,
            ),
            (
                De::Ingles,
                "https://en.wikisource.org",
                Idioma::Ingles,
                None,
            ),
            (
                De::Chino,
                "https://zh.wikisource.org",
                Idioma::Otro,
                Some("zh"),
            ),
        ] {
            undaload_idioma::con(app, || {
                assert_eq!(bases(SourceKind::Wikisource), Some(&[web][..]));
                let hits = parsear(SourceKind::Wikisource, cuerpo, "").expect("se lee");
                assert_eq!(hits.len(), 2, "ni los capítulos ni las sentencias");
                for h in &hits {
                    assert_eq!((h.idioma, h.procedencia.lengua), (idioma, lengua));
                    let enlace = h.source_url.as_deref().expect("lleva a su página");
                    assert!(enlace.starts_with(&format!("{web}/wiki/")), "{enlace}");
                }
            });
        }
    }

    #[tokio::test]
    async fn manda_el_idioma_que_se_pide() {
        use super::super::bases;
        let web = |pedida: Option<&str>| {
            lenguas::en_la_que_pide(pedida.map(str::to_owned), async {
                bases(SourceKind::Wikisource).expect("tiene web")[0]
            })
        };
        assert_eq!(web(Some("fr")).await, "https://fr.wikisource.org");
        assert_eq!(web(Some("zh")).await, "https://zh.wikisource.org");
        // De una que la app no conoce, la suya.
        assert_eq!(web(Some("eu")).await, "https://es.wikisource.org");
        assert_eq!(web(None).await, "https://es.wikisource.org");
    }

    #[test]
    fn consulta_pide_maxlag() {
        assert!(ruta_busqueda("Don Quijote").contains("maxlag=5"));
    }
}
