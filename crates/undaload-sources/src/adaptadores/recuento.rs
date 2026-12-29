//! Cuántas filas trae una respuesta antes de leerla, cuántas dice la fuente que hay en total y por
//! dónde se sigue. Con lo primero se sabe lo que se pierde al leer; con lo demás, si hay más páginas.

use serde_json::Value;

use crate::source::SourceKind;

use super::{abiertas, bibliotecas, catalogos, gutenberg, linuxtracker};

/// Lo que se sabe de una respuesta sin leer sus filas.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recuento {
    /// Archivos o torrents que trae.
    pub filas: usize,
    /// Entradas de la página: una película con varios torrents es una entrada.
    pub entradas: usize,
    /// Lo que dice la fuente que hay entre todas las páginas.
    pub total: Option<u64>,
    /// Lo que pide la fuente para dar la página siguiente, si no va por número.
    pub marca: Option<String>,
}

/// Cuenta lo que trae `cuerpo`. `None` si la fuente da un catálogo entero que se filtra aquí, donde lo
/// que llega no dice nada de la búsqueda, o si no se entiende.
#[must_use]
pub fn contar(kind: SourceKind, ruta: &str, cuerpo: &str) -> Option<Recuento> {
    let _ = ruta;
    if kind == SourceKind::Gutenberg {
        return gutenberg::contar(cuerpo);
    }
    if kind == SourceKind::LinuxTracker {
        let filas = linuxtracker::parse(cuerpo).ok()?.len();
        return Some(Recuento {
            filas,
            entradas: filas,
            total: linuxtracker::paginas(cuerpo).map(|n| n * linuxtracker::POR_PAGINA as u64),
            marca: None,
        });
    }
    if kind == SourceKind::Openclipart {
        let (entradas, marca) = abiertas::sigue_openclipart(cuerpo)?;
        return Some(Recuento {
            filas: entradas,
            entradas,
            total: None,
            marca,
        });
    }
    // De estas se cuentan las fichas y no las filas: aquí se apartan las que no llevan lo escrito en el título, y eso no es
    // no haberlas entendido.
    let fichas = match kind {
        SourceKind::FreeTechBooks => Some(catalogos::fichas_de_free_tech_books(cuerpo)),
        SourceKind::OpenGameArt => Some(catalogos::fichas_de_opengameart(cuerpo)),
        SourceKind::Gallica => Some(bibliotecas::registros_de_gallica(cuerpo)),
        _ => None,
    };
    if let Some((entradas, total)) = fichas {
        return Some(Recuento {
            entradas,
            total,
            ..Recuento::default()
        });
    }
    let (lista, total) = donde(kind)?;
    let v: Value = serde_json::from_str(cuerpo).ok()?;
    let entradas: Vec<&Value> = match v.pointer(lista) {
        Some(Value::Array(varias)) => varias.iter().collect(),
        Some(Value::Object(varias)) => varias.values().collect(),
        // Sin resultados, Commons omite la lista.
        _ => Vec::new(),
    };
    let entradas: Vec<&Value> = entradas.into_iter().collect();
    let dentro = match kind {
        SourceKind::Zenodo => "files",
        _ => "",
    };
    let filas = if matches!(kind, SourceKind::Smithsonian | SourceKind::Imslp) {
        // Varias filas son archivos del mismo objeto, u otros nombres de la misma obra: que se junten no es no
        // entenderlas.
        0
    } else if dentro.is_empty() {
        entradas.len()
    } else {
        entradas
            .iter()
            .map(|e| e[dentro].as_array().map_or(0, Vec::len))
            .sum()
    };
    Some(Recuento {
        filas,
        entradas: entradas.len(),
        total: v.pointer(total).and_then(Value::as_u64),
        marca: match kind {
            SourceKind::EuropePmc => v["nextCursorMark"].as_str().map(str::to_owned),
            _ => None,
        },
    })
}

/// Dónde está la lista y dónde el total, en las que contestan con JSON.
fn donde(kind: SourceKind) -> Option<(&'static str, &'static str)> {
    // Una ruta que no existe: esa fuente no dice cuántas hay.
    const NO_DICE: &str = "/no-dice";
    Some(match kind {
        SourceKind::GitLab | SourceKind::HuggingFace => ("", NO_DICE),

        SourceKind::InternetArchive | SourceKind::LibriVox => {
            ("/response/docs", "/response/numFound")
        }
        SourceKind::OpenLibrary => ("/docs", "/numFound"),
        SourceKind::WikimediaCommons => ("/query/pages", NO_DICE),
        SourceKind::PeerTube => ("/data", "/total"),
        SourceKind::Wikisource => ("/query/search", "/query/searchinfo/totalhits"),
        SourceKind::Zenodo => ("/hits/hits", "/hits/total"),
        SourceKind::DatosGob => ("/result/items", NO_DICE),
        SourceKind::OpenAlex => ("/results", "/meta/count"),
        SourceKind::Nasa => ("/collection/items", "/collection/metadata/total_hits"),
        SourceKind::Openface => ("/items", "/total"),

        SourceKind::GitHub => ("/items", "/total_count"),

        SourceKind::AmbientCg => ("/assets", "/totalResults"),
        SourceKind::Imslp => ("/query/search", NO_DICE),
        SourceKind::MitOcw => ("/results", "/count"),
        SourceKind::Smithsonian => ("/rows", "/rowCount"),
        SourceKind::EuropePmc => ("/resultList/result", "/hitCount"),
        SourceKind::Modrinth => ("/hits", "/total_hits"),
        SourceKind::OpenAire => ("/response/results/result", "/response/header/total/$"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_sabe_cuantas_tiene_aunque_solo_se_enseñen_las_que_encajan() {
        for (kind, cuerpo, entradas, total) in [
            (
                SourceKind::FreeTechBooks,
                "<p>\n\t101 results in the catalog.</p><article class=\"book-card x\"><article class=\"book-card y\">",
                2,
                Some(101),
            ),
            (
                SourceKind::Gallica,
                "<srw:numberOfRecords>98335</srw:numberOfRecords><srw:record></srw:record>",
                1,
                Some(98_335),
            ),
            (
                SourceKind::Smithsonian,
                r#"{"rows":[{},{},{}],"rowCount":183}"#,
                3,
                Some(183),
            ),
        ] {
            let r = contar(kind, "/", cuerpo).expect("se entiende");
            assert_eq!(
                (r.filas, r.entradas, r.total),
                (0, entradas, total),
                "{kind:?}"
            );
        }
        let pmc = r#"{"hitCount":60,"nextCursorMark":"AoI=","resultList":{"result":[{}]}}"#;
        let r = contar(SourceKind::EuropePmc, "/", pmc).expect("se entiende");
        assert_eq!((r.total, r.marca.as_deref()), (Some(60), Some("AoI=")));
    }
}
