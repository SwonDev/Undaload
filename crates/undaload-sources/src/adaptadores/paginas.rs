//! Qué pedir después de una respuesta para que la misma fuente dé más. Comprobado en vivo el 22 de
//! diciembre de 2026.

use crate::category::Category;
use crate::magnet::encode_component;
use crate::source::SourceKind;

use super::recuento::Recuento;
use super::{catalogos, gutenberg, linuxtracker};

/// Páginas que se piden de una fuente en una búsqueda, contando la primera.
const MAXIMO: u32 = 40;

/// La ruta de la página `numero` (la primera es la 1), después de haber leído la anterior; `None` si no
/// hay más o la fuente no las tiene. `primera` es la ruta de la primera.
#[must_use]
pub fn siguiente(
    kind: SourceKind,
    primera: &str,
    categoria: Option<Category>,
    numero: u32,
    anterior: &Recuento,
) -> Option<String> {
    let ultima = MAXIMO;
    let _ = categoria;
    if !(2..=ultima).contains(&numero) {
        return None;
    }
    let por_pagina = por_pagina(kind)?;
    let vistas = usize::try_from(numero - 1).ok()? * por_pagina;
    let quedan = match anterior.total {
        Some(total) => total > vistas as u64 && anterior.entradas > 0,
        None => anterior.entradas >= por_pagina,
    };
    if !quedan {
        return None;
    }
    let con = |parametro: String| Some(format!("{primera}&{parametro}"));
    match kind {
        SourceKind::DatosGob => {
            Some(primera.replacen("_page=0", &format!("_page={}", numero - 1), 1))
        }

        SourceKind::EuropePmc => con(format!(
            "cursorMark={}",
            encode_component(anterior.marca.as_deref()?)
        )),
        SourceKind::Modrinth | SourceKind::AmbientCg | SourceKind::MitOcw => {
            con(format!("offset={vistas}"))
        }
        SourceKind::Openclipart => {
            let desde = anterior.marca.as_deref()?;
            Some(primera.replacen("&offset=0", &format!("&offset={desde}"), 1))
        }
        SourceKind::Smithsonian => con(format!("start={vistas}")),
        SourceKind::Gallica => con(format!("startRecord={}", vistas + 1)),
        SourceKind::FreeTechBooks => Some(format!("/page/{numero}{primera}")),

        SourceKind::OpenGameArt => con(format!("page={}", numero - 1)),
        SourceKind::Openface => con(format!("offset={vistas}")),

        SourceKind::PeerTube => con(format!("start={vistas}")),
        SourceKind::Wikisource | SourceKind::Imslp => con(format!("sroffset={vistas}")),
        SourceKind::WikimediaCommons => con(format!("gsroffset={vistas}")),
        SourceKind::Gutenberg => con(format!("start_index={}", vistas + 1)),
        _ => con(format!("page={numero}")),
    }
}

/// Entradas de una página llena.
fn por_pagina(kind: SourceKind) -> Option<usize> {
    Some(match kind {
        SourceKind::Smithsonian => 100,

        SourceKind::AmbientCg => 40,

        SourceKind::InternetArchive | SourceKind::Openface | SourceKind::Wikisource => 50,

        SourceKind::LibriVox
        | SourceKind::OpenLibrary
        | SourceKind::PeerTube
        | SourceKind::Nasa
        | SourceKind::GitHub
        | SourceKind::GitLab
        | SourceKind::Modrinth => 30,

        // Da veinticinco aunque se le pidan cincuenta.
        SourceKind::Zenodo => 25,

        SourceKind::Gutenberg => gutenberg::POR_PAGINA,
        SourceKind::Gallica | SourceKind::EuropePmc => 25,
        SourceKind::LinuxTracker => linuxtracker::POR_PAGINA,
        SourceKind::OpenGameArt => catalogos::POR_PAGINA_DE_OPENGAMEART,
        SourceKind::WikimediaCommons
        | SourceKind::DatosGob
        | SourceKind::OpenAire
        | SourceKind::Imslp
        | SourceKind::MitOcw
        | SourceKind::FreeTechBooks => 20,

        SourceKind::OpenAlex => 10,
        // Unas páginas traen más que otras: dice ella si hay más.
        SourceKind::Openclipart => 1,
        _ => return None,
    })
}
