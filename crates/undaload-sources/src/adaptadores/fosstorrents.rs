//! FOSS Torrents: un RSS con todos sus `.torrent` de software libre, filtrado en local.

use crate::category::Category;
use crate::hit::SearchHit;
use crate::juego::{Encaje, Juego, Permiso};
use crate::net::client::es_url_http;
use crate::rank::palabras_clave;
use crate::source::SourceKind;

use super::comunes::{contiene_todos, fecha, resultado};
use super::rss::rss_items;

/// El feed no dice qué es cada cosa: estos son los proyectos que son juegos.
const JUEGOS: [&str; 19] = [
    "0ad",
    "bzflag",
    "endless-sky",
    "flight-gear",
    "freecol",
    "openrct2",
    "openttd",
    "pioneer",
    "simutrans",
    "speed-dreams",
    "stigma",
    "supertux",
    "supertuxkart",
    "teeworlds",
    "unvanquished",
    "urban-terror",
    "warzone-2100",
    "wesnoth",
    "xonotic",
];

pub(crate) fn parse(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    let items = rss_items(cuerpo).map_err(|e| format!("fosstorrents: {e}"))?;
    let tokens = palabras_clave(texto);
    let mut hits = Vec::new();
    for item in items {
        // «Torrent for 0ad - macOS (aarch64)»: trae el nombre corto del proyecto.
        if !contiene_todos(&format!("{} {}", item.title, item.description), &tokens) {
            continue;
        }
        // El `guid` no es un infohash: solo vale el `.torrent` del enlace.
        let Some(torrent) = item
            .link
            .as_deref()
            .filter(|u| es_url_http(u) && u.starts_with("https://") && u.ends_with(".torrent"))
        else {
            continue;
        };
        let proyecto = item
            .description
            .strip_prefix("Torrent for ")
            .and_then(|d| d.split_once(" - "))
            .map(|(nombre, _)| nombre);
        let categoria = if proyecto.is_some_and(|p| JUEGOS.contains(&p)) {
            Category::Games
        } else {
            Category::Programas
        };
        let mut hit = resultado(SourceKind::FossTorrents, categoria, item.title.clone());
        hit.torrent_url = Some(torrent.to_owned());
        hit.added = item.campo("pubdate").and_then(fecha);
        hit.trusted = Some(true);
        hits.push(hit);
    }
    Ok(hits)
}

/// Los juegos: lo mismo, con el sistema para el que es cada uno, que su título dice detrás del nombre
/// («SuperTuxKart 1.5 - Windows (x86_64)»).
pub(crate) fn parse_juegos(cuerpo: &str, texto: &str) -> Result<Vec<(SearchHit, Juego)>, String> {
    Ok(parse(cuerpo, texto)?
        .into_iter()
        .map(|hit| {
            let juego = Juego {
                encaje: encaje(&hit.title),
                permiso: Permiso::Dado("Libre, según FOSS Torrents".to_owned()),
                ..Juego::default()
            };
            (hit, juego)
        })
        .collect())
}

fn encaje(titulo: &str) -> Encaje {
    let Some((_, sistema)) = titulo.rsplit_once(" - ") else {
        return Encaje::NoConsta;
    };
    let palabras = crate::hit::tokenize(sistema);
    let dice = |lista: &[&str]| palabras.iter().any(|p| lista.contains(&p.as_str()));
    if dice(&["macos", "darwin", "mac", "osx"]) {
        Encaje::SegunSuAutor
    } else if dice(&["windows", "linux", "android", "switch", "ios", "freebsd"]) {
        Encaje::No
    } else {
        Encaje::NoConsta
    }
}
