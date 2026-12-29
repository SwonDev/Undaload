//! HDRI, texturas y modelos de Poly Haven, todos CC0. Su API no busca: da el catálogo entero, que
//! se filtra aquí, y los archivos de cada cosa al ir a bajarla. Sus condiciones piden que el
//! programa se identifique y que se vea de dónde sale cada resultado.

use serde_json::Value;

use crate::caratulas::admitida;
use crate::category::{Category, Recurso};
use crate::hit::SearchHit;
use crate::procedencia::huella;
use crate::rank::{palabras_clave, plegar};
use crate::source::SourceKind;

use super::comunes::{contiene_todos, json_u64, resultado, texto_json};

/// El catálogo entero.
pub(crate) const RUTA: &str = "/assets?type=all";

/// Cuántos como mucho de una misma búsqueda, los más bajados primero.
const TOPE: usize = 40;

/// Un archivo de los que forman un recurso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archivo {
    /// Dónde va, relativo a la carpeta del recurso: `textures/x.jpg`.
    pub ruta: String,
    /// Dirección, siempre `https://`.
    pub url: String,
    /// MD5 publicado, si lo hay.
    pub huella: Option<String>,
    /// Tamaño en bytes.
    pub tamano: Option<u64>,
}

pub(crate) fn parse(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("polyhaven: {e}"))?;
    let Some(catalogo) = v.as_object() else {
        return Err("polyhaven: el catálogo no es el esperado".to_owned());
    };
    let palabras = palabras_clave(texto);
    let mut encontrados: Vec<(u64, SearchHit)> = catalogo
        .iter()
        .filter_map(|(id, dato)| {
            if !es_nombre(id) {
                return None;
            }
            let nombre = texto_json(&dato["name"])?;
            let clase = match json_u64(&dato["type"])? {
                0 => Recurso::Hdri,
                1 => Recurso::Textura,
                2 => Recurso::Modelo3d,
                _ => return None,
            };
            let mut dicho = plegar(nombre);
            for lista in [&dato["tags"], &dato["categories"]] {
                for palabra in lista.as_array().into_iter().flatten() {
                    dicho.push(' ');
                    dicho.push_str(palabra.as_str().unwrap_or_default());
                }
            }
            if !contiene_todos(&dicho, &palabras) {
                return None;
            }
            let mut hit = resultado(SourceKind::PolyHaven, Category::Recursos, nombre.to_owned());
            hit.category_code = Some(clase.id().to_owned());
            hit.source_url = Some(format!("https://polyhaven.com/a/{id}"));
            hit.added = dato["date_published"].as_i64();
            let bajadas = json_u64(&dato["download_count"]).unwrap_or(0);
            hit.grabs = Some(bajadas);
            let autores: Vec<&str> = dato["authors"]
                .as_object()
                .into_iter()
                .flat_map(|a| a.keys().map(String::as_str))
                .collect();
            hit.procedencia.autor = Some(if autores.is_empty() {
                "Poly Haven".to_owned()
            } else {
                format!("{} en Poly Haven", autores.join(", "))
            });
            hit.procedencia.licencia = Some("CC0-1.0".to_owned());
            let imagen = texto_json(&dato["thumbnail_url"]).filter(|u| admitida(u));
            hit.procedencia.miniatura = imagen.map(str::to_owned);
            // Su servidor la da al tamaño que se le pida.
            let grande = imagen.and_then(|u| u.split_once('?'));
            hit.procedencia.muestras = grande
                .map(|(u, _)| format!("{u}?width=1024&height=1024"))
                .into_iter()
                .collect();
            Some((bajadas, hit))
        })
        .collect();
    encontrados.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
    Ok(encontrados.into_iter().take(TOPE).map(|(_, h)| h).collect())
}

fn es_nombre(texto: &str) -> bool {
    !texto.is_empty()
        && texto.len() <= 120
        && texto
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Dónde se piden los archivos de un resultado, por la página que lo señala.
#[must_use]
pub fn ruta_de_archivos(pagina: &str) -> Option<String> {
    let id = pagina.strip_prefix("https://polyhaven.com/a/")?;
    es_nombre(id).then(|| format!("/files/{id}"))
}

/// Los archivos que hay que bajar, el principal delante: el `.hdr` de 2K de un panorama, o el
/// `glTF` de 2K de un modelo o una textura con todo lo que nombra.
#[must_use]
pub fn archivos(cuerpo: &str) -> Vec<Archivo> {
    let Ok(v) = serde_json::from_str::<Value>(cuerpo) else {
        return Vec::new();
    };
    if let Some(panorama) = v.get("hdri") {
        let elegido = ["2k", "1k"].iter().find_map(|r| panorama[*r].get("hdr"));
        return elegido.and_then(|a| archivo(None, a)).into_iter().collect();
    }
    let paquete = ["2k", "1k"].iter().find_map(|r| v["gltf"][*r].get("gltf"));
    let Some(paquete) = paquete else {
        return Vec::new();
    };
    let Some(principal) = archivo(None, paquete) else {
        return Vec::new();
    };
    let mut todos = vec![principal];
    for (ruta, dato) in paquete["include"].as_object().into_iter().flatten() {
        // Sin un solo archivo el modelo no abre: si uno no vale, no se ofrece ninguno.
        match archivo(Some(ruta), dato) {
            Some(a) => todos.push(a),
            None => return Vec::new(),
        }
    }
    todos
}

fn archivo(ruta: Option<&str>, dato: &Value) -> Option<Archivo> {
    let url = texto_json(&dato["url"])
        .filter(|u| u.starts_with("https://dl.polyhaven.org/"))
        .filter(|u| SearchHit::es_descarga_directa_valida(u))?;
    let ruta = match ruta {
        Some(ruta) => ruta,
        None => url.rsplit('/').next()?,
    };
    // Una ruta que sube o que empieza en la raíz saldría de la carpeta del recurso.
    let tramos: Vec<&str> = ruta.split('/').collect();
    let sana = tramos.len() <= 3
        && tramos
            .iter()
            .all(|t| !t.is_empty() && !t.starts_with('.') && !t.contains(['\\', ':', '\0']));
    Some(Archivo {
        ruta: sana.then(|| ruta.to_owned())?,
        url: url.to_owned(),
        huella: Some(huella(dato["md5"].as_str()?)?),
        tamano: json_u64(&dato["size"]),
    })
}
