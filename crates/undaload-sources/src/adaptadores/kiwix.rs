//! Kiwix: enciclopedias y manuales libres en un solo archivo `.zim`, para leerlos sin conexión.
//! Publica su catálogo entero (OPDS): se pide, se guarda en memoria un día mientras la app siga
//! abierta y se busca aquí, así que lo que se escribe no sale del Mac. Se baja por el `.torrent` que acompaña a cada archivo.

use crate::category::Category;
use crate::hit::SearchHit;
use crate::idioma::Idioma;
use crate::rank::{self, Cobertura};
use crate::source::SourceKind;

use super::comunes::{fecha, resultado};
use super::lenguas;
use super::rss::{RssItem, rss_items};

/// El catálogo completo, unos 500 KB comprimidos.
pub(crate) const RUTA_CATALOGO: &str = "/catalog/v2/entries?count=-1";

/// Lo que se enseña de una búsqueda: «wikipedia» sola casa con cientos de ediciones.
const MAXIMO: usize = 400;

const DESCARGAS: &str = "https://lb.download.kiwix.org/zim/";

pub(crate) fn parse(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    let items = rss_items(cuerpo).map_err(|e| format!("kiwix: {e}"))?;
    // Un catálogo del que no se entiende nada no es una búsqueda sin resultados.
    if !items.is_empty() && !items.iter().any(|i| archivo_de(i).is_some()) {
        return Err("kiwix: el catálogo ha cambiado de forma".to_owned());
    }
    let buscado = [rank::palabras_clave(texto)];
    if buscado[0].is_empty() {
        return Ok(Vec::new());
    }
    let mut hallados: Vec<((u8, bool), SearchHit)> =
        items.iter().filter_map(|i| leer(i, &buscado)).collect();
    // Primero en el idioma que se busca, luego en inglés; en cada idioma, antes las obras enteras (`_all`) que las
    // de un tema, para que el recorte no se las lleve.
    hallados.sort_by_key(|(puesto, _)| *puesto);
    Ok(hallados.into_iter().take(MAXIMO).map(|(_, h)| h).collect())
}

/// Dónde está su archivo, sin el servidor. Hasta diciembre de 2026 el catálogo enlazaba su `.meta4`.
fn archivo_de(item: &RssItem) -> Option<&str> {
    let ruta = item.enclosure_url.as_deref()?.strip_prefix(DESCARGAS)?;
    Some(ruta.strip_suffix(".meta4").unwrap_or(ruta))
        .filter(|a| a.ends_with(".zim") && !a.contains(['?', '#']) && !a.contains(".."))
}

/// El resultado de una entrada y su puesto, si lleva todo lo buscado.
fn leer(item: &RssItem, buscado: &[Vec<String>]) -> Option<((u8, bool), SearchHit)> {
    let nombre = item.campo("name").unwrap_or_default();
    let lleva = |texto: &str| rank::cobertura(buscado, texto) == Cobertura::Toda;
    // Una palabra suelta en el resumen no dice de qué trata; dos o más, sí.
    let casa = lleva(&format!("{} {nombre}", item.title))
        || buscado[0].len() > 1 && lleva(&format!("{} {}", item.title, item.description));
    if !casa {
        return None;
    }
    let archivo = archivo_de(item)?;
    let pagina = archivo.rsplit('/').next()?.strip_suffix(".zim")?;
    let lenguas = item.campo("language").unwrap_or_default();
    let suyas = serde_json::json!(
        lenguas
            .split(',')
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
    );
    let declarado = lenguas::declarado(&suyas);
    let (puesto, (idioma, lengua)) = if lenguas::es_la_de_ahora(declarado) {
        (0, declarado)
    } else if lenguas.split(',').any(|l| l == "eng") {
        (1, (Idioma::Ingles, None))
    } else {
        (2, declarado)
    };
    let mut detalles = Vec::new();
    match item.campo("flavour") {
        Some("maxi" | "full") => detalles.push("completa"),
        Some("nopic") => detalles.push("sin imágenes"),
        Some("mini") => detalles.push("resumida"),
        _ => {}
    }
    if puesto == 2 && !lenguas.is_empty() {
        detalles.push(lenguas);
    }
    let mut titulo = item.title.clone();
    if !detalles.is_empty() {
        titulo = format!("{titulo} ({})", detalles.join(", "));
    }
    let mut hit = resultado(SourceKind::Kiwix, Category::Libros, titulo);
    hit.idioma = idioma;
    hit.procedencia.lengua = lengua;
    hit.category_code = Some("ZIM · se lee aquí".to_owned());
    hit.torrent_url = Some(format!("{DESCARGAS}{archivo}.torrent"));
    hit.source_url = Some(format!("https://browse.library.kiwix.org/content/{pagina}"));
    hit.size = item.enclosure_length;
    hit.file_count = Some(1);
    hit.added = item.campo("updated").and_then(fecha);
    hit.trusted = Some(true);
    Some(((puesto, !nombre.contains("_all")), hit))
}
