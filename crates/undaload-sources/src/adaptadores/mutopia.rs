//! Partituras de Mutopia: cada obra en PDF para imprimir y en MIDI para oírla, con la licencia que
//! declara su ficha. La web no tiene API: se lee la tabla de su buscador.

use crate::category::{Category, Recurso};
use crate::hit::SearchHit;
use crate::magnet::encode_component;
use crate::rank::plegar;
use crate::source::SourceKind;
use crate::texto::desescapar;

use super::comunes::resultado;

/// Su buscador no encuentra nada si la pregunta lleva tildes o diéresis.
pub(crate) fn ruta_busqueda(texto: &str) -> String {
    format!(
        "/cgibin/make-table.cgi?searchingfor={}",
        encode_component(&plegar(texto))
    )
}

const TABLA: &str = "<table class=\"table-bordered result-table\">";
const ARCHIVOS: &str = "https://www.mutopiaproject.org/ftp/";

pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    if !cuerpo.contains("Mutopia") {
        return Err("mutopia: la página no es la esperada".to_owned());
    }
    Ok(cuerpo
        .split(TABLA)
        .skip(1)
        .filter_map(|t| t.split_once("</table>").map(|(t, _)| t))
        .flat_map(obra)
        .collect())
}

/// Lo que hay dentro de cada celda, sin etiquetas.
fn celdas(tabla: &str) -> Vec<String> {
    tabla
        .split("<td")
        .skip(1)
        .filter_map(|c| c.split_once('>')?.1.split_once("</td>"))
        .map(|(dentro, _)| {
            let mut limpio = String::new();
            let mut etiqueta = false;
            for letra in dentro.chars() {
                match letra {
                    '<' => etiqueta = true,
                    '>' => etiqueta = false,
                    otra if !etiqueta => limpio.push(otra),
                    _ => {}
                }
            }
            desescapar(limpio.trim())
                .replace('\u{a0}', " ")
                .trim()
                .to_owned()
        })
        .collect()
}

fn obra(tabla: &str) -> Vec<SearchHit> {
    let celdas = celdas(tabla);
    let (Some(titulo), Some(autor)) = (celdas.first(), celdas.get(1)) else {
        return Vec::new();
    };
    let autor = autor.strip_prefix("by ").unwrap_or(autor);
    let instrumento = celdas
        .get(4)
        .map_or("", |i| i.strip_prefix("for ").unwrap_or(i));
    // La licencia enlaza a la página legal; se toma el texto de esa celda.
    let licencia = celdas
        .iter()
        .find(|c| c.starts_with("Public Domain") || c.starts_with("Creative Commons"));
    let enlace = |final_: &str| {
        tabla.split("href=\"").skip(1).find_map(|trozo| {
            let url = trozo.split_once('"')?.0;
            (url.starts_with(ARCHIVOS)
                && url.ends_with(final_)
                && !url.contains("..")
                && SearchHit::es_descarga_directa_valida(url))
            .then(|| url.to_owned())
        })
    };
    let pagina = tabla
        .split("href=\"piece-info.cgi?id=")
        .nth(1)
        .and_then(|t| t.split_once('"'))
        .filter(|(id, _)| id.bytes().all(|b| b.is_ascii_digit()))
        .map(|(id, _)| format!("https://www.mutopiaproject.org/cgibin/piece-info.cgi?id={id}"));
    [("-a4.pdf", "Partitura PDF"), (".mid", "MIDI")]
        .iter()
        .filter_map(|(final_, clase)| {
            let url = enlace(final_).or_else(|| {
                // Algunas obras se publican en varias páginas, comprimidas.
                (*final_ == "-a4.pdf")
                    .then(|| enlace("-a4-pdfs.zip"))
                    .flatten()
            })?;
            let mut nombre = format!("{titulo} — {autor}");
            if !instrumento.is_empty() {
                nombre.push_str(&format!(" ({instrumento})"));
            }
            let mut hit = resultado(
                SourceKind::Mutopia,
                Category::Recursos,
                format!("{nombre} · {clase}"),
            );
            hit.category_code = Some(Recurso::Partitura.id().to_owned());
            hit.descarga_directa = Some(url);
            hit.file_count = Some(1);
            hit.source_url.clone_from(&pagina);
            hit.procedencia.autor = Some(autor.to_owned());
            hit.procedencia.licencia = licencia.cloned();
            Some(hit)
        })
        .collect()
}
