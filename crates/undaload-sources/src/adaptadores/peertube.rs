//! `PeerTube`: la búsqueda va por `SepiaSearch`, que reúne las instancias; los archivos de cada vídeo
//! los da su propia instancia en una ficha que solo se pide al descargar.

use serde_json::Value;

use crate::category::Category;
use crate::hit::SearchHit;
use crate::idioma::Idioma;
use crate::magnet::{encode_component, parse_magnet};
use crate::source::SourceKind;

use super::comunes::{fecha, json_u64, resultado, texto_json};

/// Por encima de estas líneas solo se baja si no hay nada más pequeño.
const LINEAS_PREFERIDAS: u64 = 1080;

/// Una forma de bajar un vídeo, según su ficha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnlacePeerTube {
    /// El archivo por HTTPS. Va primero: quienes lo comparten son sobre todo navegadores, a los que
    /// el motor de torrents no llega, así que por torrent acabaría saliendo del mismo servidor y
    /// tras esperar a que se dé por atascado.
    Directa(String),
    /// `.torrent` de la instancia, con su semilla web.
    Torrent(String),
    /// Magnet: el último recurso, porque sus metadatos dependen de que alguien lo comparta.
    Magnet(String),
}

pub(crate) fn ruta_busqueda(texto: &str) -> String {
    let q = encode_component(texto.trim());
    format!("/api/v1/search/videos?search={q}&count=30&nsfw=false")
}

/// Servidor de una dirección `https` sin usuario ni puerto, que es todo lo que se admite.
fn servidor(url: &str) -> Option<(String, reqwest::Url)> {
    let parsed = reqwest::Url::parse(url).ok()?;
    let limpia = parsed.scheme() == "https"
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.port().is_none();
    let host = parsed.host_str().filter(|h| h.contains('.'))?.to_owned();
    limpia.then_some((host, parsed))
}

fn es_uuid(texto: &str) -> bool {
    texto.len() == 36 && texto.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// Las licencias de `PeerTube` son las de Creative Commons dichas con palabras.
fn licencia(dicha: &str) -> String {
    match dicha {
        "Attribution" => "CC-BY",
        "Attribution - Share Alike" => "CC-BY-SA",
        "Attribution - No Derivatives" => "CC-BY-ND",
        "Attribution - Non Commercial" => "CC-BY-NC",
        "Attribution - Non Commercial - Share Alike" => "CC-BY-NC-SA",
        "Attribution - Non Commercial - No Derivatives" => "CC-BY-NC-ND",
        "Public Domain Dedication" => "CC0",
        otra => otra,
    }
    .to_owned()
}

pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("peertube: {e}"))?;
    let Some(videos) = v["data"].as_array() else {
        return Err("peertube: respuesta sin data".to_owned());
    };
    let mut hits = Vec::new();
    for video in videos {
        if video["isLive"].as_bool() == Some(true) {
            continue;
        }
        let (Some(titulo), Some(uuid), Some((host, _))) = (
            texto_json(&video["name"]),
            video["uuid"].as_str().filter(|u| es_uuid(u)),
            video["url"].as_str().and_then(servidor),
        ) else {
            continue;
        };
        let mut hit = resultado(SourceKind::PeerTube, Category::Movies, titulo.to_owned());
        if hit.idioma == Idioma::NoDice {
            hit.idioma = match video["language"]["id"].as_str() {
                Some("es") => Idioma::Castellano,
                Some("en") => Idioma::Ingles,
                Some(_) => Idioma::Otro,
                None => Idioma::NoDice,
            };
        }
        hit.category_code = texto_json(&video["licence"]["label"]).map(str::to_owned);
        hit.procedencia.licencia = hit.category_code.as_deref().map(licencia);
        hit.procedencia.autor = [&video["channel"], &video["account"]]
            .iter()
            .find_map(|quien| texto_json(&quien["displayName"]))
            .map(str::to_owned);
        hit.added = video["publishedAt"].as_str().and_then(fecha);
        hit.source_url = Some(format!("https://{host}/videos/watch/{uuid}"));
        hits.push(hit);
    }
    Ok(hits)
}

/// Dirección de la ficha a partir de la página del vídeo que dejó la búsqueda.
pub fn url_ficha(pagina: &str) -> Option<String> {
    let (host, parsed) = servidor(pagina)?;
    let partes: Vec<&str> = parsed.path_segments()?.collect();
    match partes.as_slice() {
        ["videos", "watch", uuid] if es_uuid(uuid) => {
            Some(format!("https://{host}/api/v1/videos/{uuid}"))
        }
        _ => None,
    }
}

/// Formas de bajar el vídeo, de la preferida a la última. El error es para la persona.
pub fn enlaces_de_ficha(cuerpo: &str) -> Result<Vec<EnlacePeerTube>, String> {
    let v: Value = serde_json::from_str(cuerpo)
        .map_err(|_| "La fuente respondió algo que no se entiende".to_owned())?;
    if v["downloadEnabled"].as_bool() == Some(false) {
        return Err("Su autor no permite descargarlo".to_owned());
    }
    let listas = std::iter::once(&v["files"]).chain(
        v["streamingPlaylists"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|lista| &lista["files"]),
    );
    let archivos: Vec<&Value> = listas.filter_map(Value::as_array).flatten().collect();
    let tiene = |archivo: &Value, pista: &str| archivo[pista].as_bool() != Some(false);
    let mut completos: Vec<&Value> = archivos
        .iter()
        .copied()
        .filter(|a| tiene(a, "hasVideo") && tiene(a, "hasAudio"))
        .collect();
    if completos.is_empty() {
        // Un vídeo mudo se baja tal cual; uno partido en dos saldría sin sonido.
        if archivos.iter().any(|a| !tiene(a, "hasVideo"))
            && archivos.iter().any(|a| !tiene(a, "hasAudio"))
        {
            return Err("Este vídeo publica la imagen y el sonido por separado".to_owned());
        }
        completos = archivos;
    }
    // La mayor resolución hasta 1080; si todas la pasan, la menor. El solo audio, lo último.
    let elegido = completos.into_iter().max_by_key(|archivo| {
        let lineas = json_u64(&archivo["resolution"]["id"]).unwrap_or(0);
        if (1..=LINEAS_PREFERIDAS).contains(&lineas) {
            (2, lineas)
        } else if lineas > LINEAS_PREFERIDAS {
            (1, u64::MAX - lineas)
        } else {
            (0, 0)
        }
    });
    let mut enlaces = Vec::new();
    if let Some(archivo) = elegido {
        let https = |campo: &str| {
            archivo[campo]
                .as_str()
                .filter(|u| SearchHit::es_descarga_directa_valida(u))
                .map(str::to_owned)
        };
        enlaces.extend(https("fileDownloadUrl").map(EnlacePeerTube::Directa));
        enlaces.extend(https("torrentDownloadUrl").map(EnlacePeerTube::Torrent));
        enlaces.extend(
            archivo["magnetUri"]
                .as_str()
                .filter(|m| parse_magnet(m).is_some_and(|p| p.infohash.is_some()))
                .map(|m| EnlacePeerTube::Magnet(m.to_owned())),
        );
    }
    if enlaces.is_empty() {
        return Err("Este vídeo no publica ningún archivo para descargar".to_owned());
    }
    Ok(enlaces)
}
