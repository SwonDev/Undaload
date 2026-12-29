//! Imágenes y vídeos de la NASA (`images-api.nasa.gov`). La búsqueda devuelve identificadores; las
//! imágenes se piden al abrir la ficha y los vídeos se localizan en el manifiesto solo al pedirlos.

use serde_json::Value;

use crate::category::Category;
use crate::hit::SearchHit;
use crate::magnet::encode_component;
use crate::source::SourceKind;

use super::comunes::{fecha, resultado, texto_json};

const PAGINA: &str = "https://images.nasa.gov/details/";
const ARCHIVOS: &str = "images-assets.nasa.gov";

pub(crate) fn ruta_busqueda(texto: &str, categoria: Option<Category>) -> String {
    let q = encode_component(texto.trim());
    let tipo = if categoria == Some(Category::Recursos) {
        "image"
    } else {
        "video"
    };
    format!("/search?q={q}&media_type={tipo}&page_size=30")
}

pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("nasa: {e}"))?;
    let Some(items) = v["collection"]["items"].as_array() else {
        return Err("nasa: respuesta sin collection.items".to_owned());
    };
    let mut hits = Vec::new();
    for item in items {
        let datos = &item["data"][0];
        let (Some(id), Some(titulo)) = (texto_json(&datos["nasa_id"]), texto_json(&datos["title"]))
        else {
            continue;
        };
        let imagen = texto_json(&datos["media_type"]) == Some("image");
        let mut hit = resultado(
            SourceKind::Nasa,
            if imagen {
                Category::Recursos
            } else {
                Category::Movies
            },
            titulo.to_owned(),
        );
        hit.added = datos["date_created"].as_str().and_then(fecha);
        hit.source_url = Some(format!("{PAGINA}{}", encode_component(id)));
        // El manifiesto de assets se consulta al abrir la ficha para elegir una imagen mayor o
        // localizar el vídeo, sin pedir muestras durante la búsqueda.
        hit.trusted = Some(true);
        // Sus normas dan lo suyo por no sujeto a derechos, con excepciones: no se da por licencia.
        hit.procedencia.autor = Some(match texto_json(&datos["center"]) {
            Some(centro) => format!("NASA ({centro})"),
            None => "NASA".to_owned(),
        });
        hits.push(hit);
    }
    Ok(hits)
}

/// Dirección del `collection.json` a partir de la página del vídeo que dejó la búsqueda.
pub fn url_coleccion(pagina: &str) -> Option<String> {
    url_coleccion_de_tipo(pagina, "video")
}

/// Manifiesto de una imagen, pedido solo desde su ficha.
pub fn url_coleccion_de_imagen(pagina: &str) -> Option<String> {
    url_coleccion_de_tipo(pagina, "image")
}

fn url_coleccion_de_tipo(pagina: &str, tipo: &str) -> Option<String> {
    let id = pagina
        .strip_prefix(PAGINA)
        .filter(|id| !id.is_empty() && !id.contains(['/', '?', '#']))?;
    Some(format!("https://{ARCHIVOS}/{tipo}/{id}/collection.json"))
}

/// El vídeo que se baja de un `collection.json`: el original y, si no, la mayor copia. Lo publica
/// con `http` y espacios sin codificar.
pub fn video_de_coleccion(cuerpo: &str) -> Option<String> {
    let lista: Vec<String> = serde_json::from_str(cuerpo).ok()?;
    let buscar = |final_: &str| {
        lista
            .iter()
            .find(|u| u.to_ascii_lowercase().ends_with(final_))
    };
    let elegido = [
        "~orig.mp4",
        "~large.mp4",
        "~medium.mp4",
        "~orig.mov",
        "~orig.m4v",
        "~orig.mpg",
        "~mobile.mp4",
        "~small.mp4",
    ]
    .into_iter()
    .find_map(buscar)?;
    let ruta = elegido
        .strip_prefix("http://")
        .or_else(|| elegido.strip_prefix("https://"))?
        .strip_prefix(ARCHIVOS)?
        .strip_prefix('/')?;
    let ruta = ruta
        .replace(' ', "%20")
        .replace('#', "%23")
        .replace('?', "%3F");
    Some(format!("https://{ARCHIVOS}/{ruta}")).filter(|u| SearchHit::es_descarga_directa_valida(u))
}

/// Imagen de mayor tamaño razonable que publica el manifiesto, antes de recurrir al medio.
pub fn imagen_de_coleccion(cuerpo: &str) -> Option<String> {
    let lista: Vec<String> = serde_json::from_str(cuerpo).ok()?;
    let elegido = [
        "~large.jpg",
        "~orig.jpg",
        "~large.png",
        "~orig.png",
        "~medium.jpg",
        "~medium.png",
    ]
    .into_iter()
    .find_map(|sufijo| {
        lista
            .iter()
            .find(|url| url.to_ascii_lowercase().ends_with(sufijo))
    })?;
    let ruta = elegido
        .strip_prefix("http://")
        .or_else(|| elegido.strip_prefix("https://"))?
        .strip_prefix(ARCHIVOS)?
        .strip_prefix('/')?;
    let ruta = ruta
        .replace(' ', "%20")
        .replace('#', "%23")
        .replace('?', "%3F");
    Some(format!("https://{ARCHIVOS}/{ruta}")).filter(|u| SearchHit::es_descarga_directa_valida(u))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busca_imagenes_y_videos_por_la_categoria_y_las_deja_para_la_ficha() {
        assert!(ruta_busqueda("Luna", Some(Category::Recursos)).contains("media_type=image"));
        assert!(ruta_busqueda("Luna", Some(Category::Movies)).contains("media_type=video"));
        let image_page = "https://images.nasa.gov/details/PIA123";
        assert_eq!(
            url_coleccion_de_imagen(image_page).as_deref(),
            Some("https://images-assets.nasa.gov/image/PIA123/collection.json")
        );
        assert_eq!(
            imagen_de_coleccion(
                r#"["https://images-assets.nasa.gov/image/PIA123/PIA123~thumb.jpg","https://images-assets.nasa.gov/image/PIA123/PIA123~large.jpg"]"#
            )
            .as_deref(),
            Some("https://images-assets.nasa.gov/image/PIA123/PIA123~large.jpg")
        );

        let hits = parse(
            r#"{"collection":{"items":[
                {"data":[{"nasa_id":"AS11 40","title":"Aldrin","media_type":"image"}]},
                {"data":[{"nasa_id":"NDTV1","title":"Apollo","media_type":"video"}]}
            ]}}"#,
        )
        .expect("respuesta de NASA");
        assert_eq!(hits[0].category, Category::Recursos);
        assert!(hits[0].procedencia.muestras.is_empty());
        assert!(hits[0].procedencia.miniatura.is_none());
        assert_eq!(hits[1].category, Category::Movies);
    }
}
