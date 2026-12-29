use super::*;

/// Lo que se dice al pedir como vídeo una lista.
pub(super) const ES_LISTA: &str = "Es una lista, no un vídeo: elige uno de ella";

/// Interpreta lo que cuenta `yt-dlp` de un vídeo.
pub(super) fn leer_contenido(
    datos: &Value,
    url: &str,
    idiomas: &[String],
) -> std::result::Result<Contenido, Fallo> {
    if datos["_type"].as_str() == Some("playlist") {
        return Err(Fallo::definitivo(ES_LISTA));
    }
    if datos["_has_drm"].as_bool() == Some(true) {
        return Err(Fallo::definitivo(FALLO_DRM));
    }
    // Su título y quién lo publica, antes de enseñarlo o de bajar nada.
    let dice = ["title", "fulltitle", "alt_title"]
        .iter()
        .filter_map(|k| datos[*k].as_str());
    let autor = autor(datos).unwrap_or_default();
    if dice
        .into_iter()
        .any(|t| crate::veto::alguno([t, &format!("{autor} {t}")]))
    {
        return Err(Fallo::definitivo(undaload_sources::veto::NO));
    }
    leer_ficha(datos, url, idiomas)
        .map(Contenido::Video)
        .ok_or_else(|| Fallo {
            rotura: true,
            ..Fallo::definitivo("En esa dirección no hay ningún vídeo")
        })
}

pub(super) fn leer_ficha(datos: &Value, url: &str, idiomas: &[String]) -> Option<Ficha> {
    let suelto = Manifiesto::leer(url);
    let emision = leer_emision(datos, ahora_unix());
    if datos["formats"].as_array().is_none_or(Vec::is_empty) && emision.is_none() {
        return None;
    }
    Some(Ficha {
        // De un manifiesto hay que guardar también de qué página salía.
        url: direccion_web(&datos["webpage_url"])
            .filter(|_| suelto.is_none())
            .unwrap_or_else(|| url.to_owned()),
        titulo: suelto
            .and_then(|m| m.titulo)
            .or_else(|| texto(&datos["title"]))
            .unwrap_or_else(|| "Vídeo".to_owned()),
        autor: autor(datos),
        duracion: duracion(datos),
        miniatura: direccion_web(&datos["thumbnail"]).or_else(|| miniatura_de_wikimedia(datos)),
        emision,
        formatos: Formatos::leer(datos),
        subtitulos: leer_subtitulos(datos),
        capitulos: datos["chapters"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| {
                Some(Trozo {
                    desde: u32::try_from(numero(&c["start_time"])?).ok()?,
                    hasta: numero(&c["end_time"]).and_then(|h| u32::try_from(h).ok()),
                })
            })
            .collect(),
        idioma: texto(&datos["language"]).filter(|i| codigo_valido(i)),
        idiomas: idiomas.to_vec(),
        con_cuenta: false,
    })
}

/// El fotograma que Wikimedia Commons hace de cada vídeo, que `yt-dlp` no cuenta: sale de la dirección del original.
fn miniatura_de_wikimedia(datos: &Value) -> Option<String> {
    const DE_VIDEO: [&str; 5] = ["webm", "ogv", "mpg", "mpeg", "mp4"];
    let ruta = datos["formats"].as_array()?.iter().find_map(|f| {
        f["url"]
            .as_str()?
            .strip_prefix("https://upload.wikimedia.org/wikipedia/commons/")
            .filter(|r| !r.starts_with("transcoded/"))
    })?;
    let ruta = ruta.split(['?', '#']).next()?;
    let archivo = ruta.rsplit('/').next()?;
    let extension = archivo.rsplit_once('.')?.1.to_ascii_lowercase();
    // El ancho es uno de los que ya tienen hechos: otro no lo dan.
    DE_VIDEO.contains(&extension.as_str()).then(|| {
        format!("https://upload.wikimedia.org/wikipedia/commons/thumb/{ruta}/330px--{archivo}.jpg")
    })
}

pub(super) fn autor(datos: &Value) -> Option<String> {
    texto(&datos["channel"]).or_else(|| texto(&datos["uploader"]))
}

pub(super) fn duracion(datos: &Value) -> Option<Duration> {
    let segundos = datos["duration"].as_f64().filter(|s| *s > 0.0)?;
    Duration::try_from_secs_f64(segundos).ok()
}

/// Texto de una línea y sin caracteres de control: lo escribe cualquiera.
pub(super) fn texto(valor: &Value) -> Option<String> {
    let limpio: String = valor
        .as_str()?
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let limpio = limpio.trim();
    (!limpio.is_empty()).then(|| limpio.to_owned())
}

pub(super) fn direccion_web(valor: &Value) -> Option<String> {
    texto(valor).filter(|u| u.starts_with("https://") || u.starts_with("http://"))
}

/// Cantidad no negativa; `yt-dlp` da decimales en las estimaciones y las velocidades.
pub(super) fn numero(valor: &Value) -> Option<u64> {
    valor.as_u64().or_else(|| {
        valor
            .as_f64()
            .filter(|n| n.is_finite() && *n >= 0.0)
            .map(|n| n as u64)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_video_de_wikimedia_lleva_su_fotograma() {
        let de = |url: &str| {
            let datos = serde_json::json!({
                "title": "Big Buck Bunny 4K",
                "formats": [
                    {"url": format!("https://upload.wikimedia.org/wikipedia/commons/transcoded/{url}/x.480p.webm")},
                    {"url": format!("https://upload.wikimedia.org/wikipedia/commons/{url}")},
                ],
            });
            miniatura_de_wikimedia(&datos)
        };
        assert_eq!(
            de("c/c0/Big_Buck_Bunny_4K.webm").as_deref(),
            Some(
                "https://upload.wikimedia.org/wikipedia/commons/thumb/c/c0/Big_Buck_Bunny_4K.webm/330px--Big_Buck_Bunny_4K.webm.jpg"
            )
        );
        // Lo que solo suena no tiene fotograma.
        assert_eq!(de("a/a1/Canto.ogg"), None);
        let otra = serde_json::json!({"formats": [{"url": "https://v.example/a/b.webm"}]});
        assert_eq!(miniatura_de_wikimedia(&otra), None);
    }
}
