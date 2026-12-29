//! LinuxTracker (`linuxtracker.org`): torrents de distribuciones Linux y programas libres, por el buscador de su web.
//! Su RSS solo trae los cincuenta últimos, y a veces son todos de la misma distribución.

use crate::category::Category;
use crate::hash::InfoHash;
use crate::hit::SearchHit;
use crate::source::SourceKind;
use crate::texto::desescapar;

use super::comunes::{fecha, resultado, tamaño};

/// Filas de una página llena.
pub(crate) const POR_PAGINA: usize = 25;

const FILA: &str = "<td class=\"torrent-name-cell\">";

/// Lee una página de su buscador, que ya viene filtrada.
pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    // Sin resultados pone este aviso en vez de la tabla.
    if !cuerpo.contains("class=\"torrent-table\"") {
        return if cuerpo.contains("class=\"empty-state\"") {
            Ok(Vec::new())
        } else {
            Err("linuxtracker: la página no trae su tabla".to_owned())
        };
    }
    Ok(cuerpo.split(FILA).skip(1).filter_map(leer).collect())
}

fn leer(fila: &str) -> Option<SearchHit> {
    let huella = entre(fila, "href=\"/torrents/", "/\"")?;
    let infohash = InfoHash::parse(huella)?;
    let titulo = entre(entre(fila, "class=\"torrent-name\"", "</a>")?, ">", "\0")?;
    let titulo = desescapar(titulo.trim()).into_owned();
    if titulo.is_empty() {
        return None;
    }
    let mut hit = resultado(SourceKind::LinuxTracker, Category::Programas, titulo);
    hit.infohash = Some(infohash);
    // El archivo lleva su rastreador y las semillas web, que con la huella sola no se saben.
    hit.torrent_url = Some(format!(
        "https://rss.linuxtracker.org/download/{huella}.torrent"
    ));
    hit.source_url = Some(format!("https://linuxtracker.org/torrents/{huella}/"));
    hit.category_code =
        entre(fila, "category-badge\">", "<").map(|c| desescapar(c.trim()).into_owned());
    hit.added = entre(fila, "<td class=\"muted-cell\">", "<").and_then(dia);
    hit.size = entre(fila, "<td class=\"numeric muted-cell\">", "<").and_then(tamaño);
    hit.seeders = entre(fila, "<td class=\"numeric seeds", "</td>").and_then(cuantos);
    hit.leechers = entre(fila, "<td class=\"numeric leeches", "</td>").and_then(cuantos);
    hit.trusted = Some(true);
    Some(hit)
}

/// Lo que hay entre `antes` y `despues`, o hasta el final si `despues` no está.
fn entre<'a>(texto: &'a str, antes: &str, despues: &str) -> Option<&'a str> {
    let resto = &texto[texto.find(antes)? + antes.len()..];
    Some(&resto[..resto.find(despues).unwrap_or(resto.len())])
}

/// «Oct 25, 2026».
fn dia(texto: &str) -> Option<i64> {
    let (mes, resto) = texto.trim().split_once(' ')?;
    let (dia, año) = resto.split_once(", ")?;
    fecha(&format!("{dia} {mes} {año}"))
}

/// Los de su rastreador y, si los dice, los de fuera: `<strong>19</strong> <small>+780 ext</small>`.
fn cuantos(celda: &str) -> Option<u64> {
    let suyos: u64 = entre(celda, "<strong>", "<")?.trim().parse().ok()?;
    let de_fuera = entre(celda, "<small>+", " ").and_then(|n| n.parse().ok());
    Some(suyos.saturating_add(de_fuera.unwrap_or(0)))
}

/// Cuántas páginas dice que hay: «Page 1 of 7». Con una sola no dice nada.
pub(crate) fn paginas(cuerpo: &str) -> Option<u64> {
    let resumen = entre(cuerpo, "pagination-summary\">", "<")?;
    resumen.rsplit(' ').next()?.parse().ok()
}
