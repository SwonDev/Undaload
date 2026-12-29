//! Las fichas en Dublin Core que dan los catálogos de bibliotecas y archivos por SRU y por OAI-PMH.

use super::pagina::{MAX_FILAS, MAX_TITULO, Marca, limpio};
use super::{de_fuera, repartir};
use crate::adaptadores::comunes;
use crate::category::Category;
use crate::hit::SearchHit;
use crate::source::SourceKind;

/// ¿Es una respuesta de esas? `inicio`, en minúsculas.
pub(super) fn lo_es(inicio: &str) -> bool {
    inicio.contains("searchretrieveresponse") || inicio.contains("<oai-pmh")
}

/// Cada ficha que tenga título y lleve a algún sitio.
pub(super) fn leer(xml: &str) -> Vec<SearchHit> {
    let mut hits = Vec::new();
    // Título, enlaces y fecha de la que se está leyendo.
    let mut ficha: Option<(Option<String>, Vec<String>, Option<String>)> = None;
    let mut resto = xml;
    while let Some(i) = resto.find('<') {
        resto = &resto[i..];
        let Some((m, sigue)) = Marca::leer(resto) else {
            resto = &resto[1..];
            continue;
        };
        resto = sigue;
        let etiqueta = m.etiqueta.rsplit(':').next().unwrap_or_default();
        if etiqueta == "dc" {
            if let Some(suya) = ficha.take() {
                hits.extend(resultado(suya));
            }
            if hits.len() >= MAX_FILAS {
                break;
            }
            ficha = (!m.cierra).then(Default::default);
            continue;
        }
        let Some((titulo, enlaces, fecha)) = ficha.as_mut().filter(|_| !m.cierra) else {
            continue;
        };
        let valor = limpio(&resto[..resto.find('<').unwrap_or(resto.len())]);
        match etiqueta {
            "title" if titulo.is_none() && !valor.is_empty() => {
                *titulo = Some(valor.chars().take(MAX_TITULO).collect());
            }
            "identifier" | "relation" | "source" if enlaces.len() < 40 => {
                // Muchos catálogos cifrados apuntan aún la dirección de antes.
                let entero = valor
                    .strip_prefix("http://")
                    .map_or_else(|| valor.clone(), |r| format!("https://{r}"));
                if entero.starts_with("https://") {
                    enlaces.push(entero);
                }
            }
            "date" if fecha.is_none() => *fecha = Some(valor),
            _ => {}
        }
    }
    hits.extend(ficha.and_then(resultado));
    hits
}

fn resultado(
    (titulo, enlaces, fecha): (Option<String>, Vec<String>, Option<String>),
) -> Option<SearchHit> {
    let mut h = comunes::resultado(SourceKind::Propio, Category::Otros, titulo?);
    repartir(&mut h, &enlaces);
    h.source_url = enlaces.into_iter().find(|u| de_fuera(u));
    h.added = fecha.as_deref().and_then(comunes::fecha);
    (h.source_url.is_some() || h.descarga_directa.is_some()).then_some(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_leen_las_fichas_de_sru_y_de_oai() {
        let ficha = |t: &str, id: &str| {
            format!(
                "<record><recordData><oai_dc:dc xmlns:dc='x'><dc:title>{t}</dc:title><dc:identifier>ISBN 1</dc:identifier><dc:identifier>{id}</dc:identifier><dc:date>2020-01-02</dc:date></oai_dc:dc></recordData></record>"
            )
        };
        let xml = format!(
            "<srw:searchRetrieveResponse>{}{}{}</srw:searchRetrieveResponse>",
            ficha("Los faros &amp; el mar", "http://a.org/ark/1"),
            ficha("Faros", "https://a.org/f/2.pdf"),
            ficha("Sin sitio", "doi:10/3"),
        );
        assert!(lo_es(&xml.to_lowercase()));
        let hits = leer(&xml);
        let [uno, dos] = &hits[..] else {
            panic!("{hits:?}")
        };
        assert_eq!(uno.title, "Los faros & el mar");
        assert_eq!(uno.source_url.as_deref(), Some("https://a.org/ark/1"));
        assert_eq!(
            dos.descarga_directa.as_deref(),
            Some("https://a.org/f/2.pdf")
        );
        assert!(leer("<OAI-PMH><record><dc:title>x").is_empty());
    }
}
