//! Lo que hace falta para seguir buscando una obra cuando con su nombre no basta: cómo se llama en otros idiomas, de quién
//! es y en cuál se basa. Todo de Wikidata (CC0) y con el número de su ficha: aquí no se manda nada escrito por nadie.

use serde_json::Value;

use super::{WIKIDATA, es_ficha, leer, legible};
use crate::autoria;
use crate::magnet::encode_component;
use crate::net::transport::HttpTransport;

/// Nombres de cada una: con más, cualquier cosa acaba pareciéndose.
const NOMBRES: usize = 6;
/// Quienes la firman.
const FIRMAN: usize = 2;
const IDIOMAS: [&str; 4] = ["es", "en", "mul", "zh"];

/// Los nombres de una obra y los de quien la hizo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Obra {
    /// El original delante; después en español, en inglés y en chino.
    pub nombres: Vec<String>,
    /// Quien la escribe, la dirige o la compone.
    pub autores: Vec<String>,
}

/// Lo que se sabe alrededor de una obra.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parientes {
    /// Ella.
    pub suya: Obra,
    /// La obra de la que sale, si consta.
    pub origen: Option<Obra>,
}

/// Averigua los de una ficha de Wikidata. Son tres preguntas como mucho.
///
/// # Errors
/// Los de la red, o que la ficha no se entienda.
pub async fn averiguar(red: &dyn HttpTransport, id: &str) -> Result<Parientes, String> {
    if !es_ficha(id) {
        return Err("no es una ficha".to_owned());
    }
    let ella = fichas(red, &[id.to_owned()]).await?;
    let (firman, de) = (firmas(&ella, id), enlaces(&ella, id, "P144"));
    // Quien firma y la obra de la que sale, en la misma pregunta.
    let otras: Vec<String> = firman.iter().chain(de.first()).cloned().collect();
    let segunda = if otras.is_empty() {
        Value::Null
    } else {
        fichas(red, &otras).await?
    };
    let mut parientes = Parientes {
        suya: Obra {
            nombres: nombres(&ella, id),
            autores: firman
                .iter()
                .filter_map(|f| un_nombre(&segunda, f))
                .collect(),
        },
        origen: None,
    };
    let Some(origen) = de.first() else {
        return Ok(parientes);
    };
    let suyas = firmas(&segunda, origen);
    let tercera = if suyas.is_empty() {
        Value::Null
    } else {
        // Sin saber de quién es se puede seguir.
        fichas(red, &suyas).await.unwrap_or_default()
    };
    parientes.origen = Some(Obra {
        nombres: nombres(&segunda, origen),
        autores: suyas
            .iter()
            .filter_map(|f| un_nombre(&tercera, f))
            .collect(),
    })
    .filter(|o| !o.nombres.is_empty());
    Ok(parientes)
}

async fn fichas(red: &dyn HttpTransport, ids: &[String]) -> Result<Value, String> {
    let url = format!(
        "{WIKIDATA}&action=wbgetentities&ids={}&props=labels|claims&languages={}",
        encode_component(&ids.join("|")),
        IDIOMAS.join("|")
    );
    let v = leer(&autoria::pedir(red, url).await?)?;
    if v.get("error").is_some() {
        return Err("ahora mismo no contesta".to_owned());
    }
    Ok(v)
}

/// A qué fichas lleva una propiedad.
fn enlaces(v: &Value, id: &str, propiedad: &str) -> Vec<String> {
    v.pointer(&format!("/entities/{id}/claims/{propiedad}"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| c.pointer("/mainsnak/datavalue/value/id")?.as_str())
        .filter(|id| es_ficha(id))
        .map(str::to_owned)
        .collect()
}

/// Quien la escribe, la compone o la dirige: el primero que conste, que en una película es quien la dirige.
fn firmas(v: &Value, id: &str) -> Vec<String> {
    ["P57", "P50", "P86", "P170"]
        .iter()
        .map(|p| enlaces(v, id, p))
        .find(|suyas| !suyas.is_empty())
        .map(|mut suyas| {
            suyas.truncate(FIRMAN);
            suyas
        })
        .unwrap_or_default()
}

fn nombres(v: &Value, id: &str) -> Vec<String> {
    let ficha = v.pointer(&format!("/entities/{id}"));
    let originales = ficha
        .and_then(|f| f.pointer("/claims/P1476")?.as_array())
        .into_iter()
        .flatten()
        .filter_map(|c| c.pointer("/mainsnak/datavalue/value"))
        .map(|t| legible(t, "text"));
    let rotulos = IDIOMAS
        .iter()
        .filter_map(|i| ficha?.pointer(&format!("/labels/{i}")))
        .map(|l| legible(l, "value"));
    let mut suyos: Vec<String> = Vec::new();
    for n in originales.chain(rotulos) {
        if !n.is_empty() && n.len() <= 120 && !suyos.iter().any(|s| s.eq_ignore_ascii_case(&n)) {
            suyos.push(n);
        }
    }
    suyos.truncate(NOMBRES);
    suyos
}

/// Cómo se llama alguien, en letras latinas si las tiene.
fn un_nombre(v: &Value, id: &str) -> Option<String> {
    IDIOMAS
        .iter()
        .filter_map(|i| v.pointer(&format!("/entities/{id}/labels/{i}")))
        .map(|l| legible(l, "value"))
        .find(|n| !n.is_empty())
}

#[cfg(test)]
mod pruebas {
    use std::sync::Mutex;

    use async_trait::async_trait;

    use super::*;
    use crate::net::{Request, Response, TransportError};

    /// Contesta a cada pregunta lo que toca, por las fichas que pide.
    struct Red(Mutex<Vec<String>>);

    #[async_trait]
    impl HttpTransport for Red {
        async fn get(&self, pide: Request) -> Result<Response, TransportError> {
            let cuerpo = if pide.url.contains("ids=Q1&") {
                r#"{"entities":{"Q1":{"labels":{"es":{"value":"Nosferatu, el vampiro"},"en":{"value":"Nosferatu"},"zh":{"value":"诺斯费拉图"}},
                "claims":{"P57":[{"mainsnak":{"datavalue":{"value":{"id":"Q2"}}}}],"P144":[{"mainsnak":{"datavalue":{"value":{"id":"Q3"}}}}],
                "P1476":[{"mainsnak":{"datavalue":{"value":{"text":"Nosferatu – Eine Symphonie des Grauens"}}}}]}}}}"#
            } else if pide.url.contains("Q3") {
                r#"{"entities":{"Q2":{"labels":{"es":{"value":"F. W. Murnau"}}},"Q3":{"labels":{"es":{"value":"Drácula"},"en":{"value":"Dracula"}},
                "claims":{"P50":[{"mainsnak":{"datavalue":{"value":{"id":"Q4"}}}}]}}}}"#
            } else {
                r#"{"entities":{"Q4":{"labels":{"mul":{"value":"Bram Stoker"}}}}}"#
            };
            self.0.lock().expect("lista").push(pide.url);
            Ok(Response {
                status: 200,
                headers: Vec::new(),
                body: cuerpo.as_bytes().to_vec(),
            })
        }
    }

    #[tokio::test]
    async fn se_sabe_como_se_llama_de_quien_es_y_en_que_se_basa() {
        let red = Red(Mutex::default());
        let p = averiguar(&red, "Q1").await.expect("contesta");
        assert_eq!(
            p.suya.nombres,
            [
                "Nosferatu – Eine Symphonie des Grauens",
                "Nosferatu, el vampiro",
                "Nosferatu",
                "诺斯费拉图"
            ]
        );
        assert_eq!(p.suya.autores, ["F. W. Murnau"]);
        let origen = p.origen.expect("se basa en otra");
        assert_eq!(
            (origen.nombres[0].as_str(), origen.autores[0].as_str()),
            ("Drácula", "Bram Stoker")
        );
        assert_eq!(red.0.lock().expect("lista").len(), 3);
        assert!(averiguar(&red, "nosferatu&x=1").await.is_err());
    }
}
