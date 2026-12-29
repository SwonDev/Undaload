//! Fuentes con permiso para compartir lo que dan: partituras de IMSLP, cursos del MIT, música de Kevin MacLeod, tipografías
//! de Google Fonts, dibujos de Openclipart y mapas de Geofabrik.

use serde_json::Value;

use crate::caratulas;
use crate::category::{Category, Recurso};
use crate::hit::SearchHit;
use crate::magnet::encode_component;
use crate::rank::palabras_clave;
use crate::source::SourceKind;
use crate::texto::desescapar;

use super::comunes::{contiene_todos, fecha, resultado, texto_json};
use super::polyhaven::Archivo;

fn json(cuerpo: &str, fuente: &str) -> Result<Value, String> {
    serde_json::from_str(cuerpo).map_err(|e| format!("{fuente}: {e}"))
}

// ---------------------------------------------------------------------------------------------- IMSLP

/// Su `robots.txt` deja la API y no la descarga de archivos, que además pide aceptar sus condiciones: se abre la obra.
pub(crate) fn ruta_imslp(texto: &str) -> String {
    format!(
        "/api.php?action=query&list=search&srsearch={}&srnamespace=0&srlimit=20&format=json",
        encode_component(texto.trim())
    )
}

/// Una fila por obra. La licencia es de cada edición y cambia por país: no se dice ninguna.
pub(crate) fn imslp(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v = json(cuerpo, "imslp")?;
    let Some(obras) = v["query"]["search"].as_array() else {
        return Err("imslp: respuesta sin obras".to_owned());
    };
    let hits = obras.iter().filter_map(|obra| {
        let pagina = texto_json(&obra["title"])?;
        // Otro nombre de una obra que ya sale con el suyo.
        if texto_json(&obra["snippet"]).is_some_and(|s| s.starts_with("#REDIRECT")) {
            return None;
        }
        // «6 Cello Suites, BWV 1007-1012 (Bach, Johann Sebastian)».
        let (titulo, autor) = pagina
            .strip_suffix(')')
            .and_then(|p| p.rsplit_once(" ("))
            .map_or((pagina, None), |(titulo, autor)| (titulo, Some(autor)));
        let autor = autor.map(|a| match a.split_once(", ") {
            Some((apellidos, nombre)) => format!("{nombre} {apellidos}"),
            None => a.to_owned(),
        });
        let nombre = autor
            .as_ref()
            .map_or_else(|| titulo.to_owned(), |autor| format!("{titulo} — {autor}"));
        let mut hit = resultado(SourceKind::Imslp, Category::Recursos, nombre);
        hit.category_code = Some(Recurso::Partitura.id().to_owned());
        hit.source_url = Some(format!(
            "https://imslp.org/wiki/{}",
            encode_component(&pagina.replace(' ', "_"))
        ));
        hit.procedencia.autor = autor;
        Some(hit)
    });
    Ok(hits.collect())
}

// ------------------------------------------------------------------------------------------------ MIT

pub(crate) fn ruta_mit(texto: &str) -> String {
    format!(
        "/api/v1/learning_resources_search/?platform=ocw&resource_type=course&q={}&limit=20",
        encode_component(texto.trim())
    )
}

pub(crate) fn mit(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v = json(cuerpo, "mit")?;
    let Some(cursos) = v["results"].as_array() else {
        return Err("mit: respuesta sin cursos".to_owned());
    };
    let hits = cursos.iter().filter_map(|curso| {
        let titulo = texto_json(&curso["title"])?;
        let pagina = texto_json(&curso["url"])
            .filter(|u| u.starts_with("https://ocw.mit.edu/courses/") && !u.contains(".."))?;
        let mut hit = resultado(
            SourceKind::MitOcw,
            Category::Libros,
            format!("{titulo} · curso del MIT"),
        );
        hit.source_url = Some(pagina.to_owned());
        hit.added = curso["last_modified"].as_str().and_then(fecha);
        let profesores: Vec<&str> = curso["runs"][0]["instructors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| texto_json(&p["full_name"]))
            .take(3)
            .collect();
        hit.procedencia.autor = (!profesores.is_empty()).then(|| profesores.join(", "));
        // Es la de su web; lo que lleva dentro de otros se marca en cada curso.
        if curso["license_cc"].as_bool() == Some(true) {
            hit.procedencia.licencia = Some("CC BY-NC-SA 4.0".to_owned());
        }
        hit.procedencia.miniatura = texto_json(&curso["image"]["url"])
            .filter(|u| caratulas::admitida(u))
            .map(str::to_owned);
        Some(hit)
    });
    Ok(hits.collect())
}

// ---------------------------------------------------------------------------------------- Incompetech

/// Su catálogo entero, unas mil cuatrocientas piezas.
pub(crate) const RUTA_INCOMPETECH: &str = "/music/royalty-free/pieces.json";

/// Se busca en el nombre y en lo que dice de cada pieza: su ánimo y sus instrumentos.
pub(crate) fn incompetech(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    const ARCHIVOS: &str = "https://incompetech.com/music/royalty-free/mp3-royaltyfree/";
    let v = json(cuerpo, "incompetech")?;
    let Some(piezas) = v.as_array() else {
        return Err("incompetech: el catálogo no es una lista".to_owned());
    };
    let palabras = palabras_clave(texto);
    let hits = piezas.iter().filter_map(|pieza| {
        let titulo = texto_json(&pieza["title"])?;
        let dicho: Vec<&str> = ["title", "feel", "instruments", "description"]
            .iter()
            .filter_map(|campo| texto_json(&pieza[*campo]))
            .collect();
        if !contiene_todos(&format!("Kevin MacLeod {}", dicho.join(" ")), &palabras) {
            return None;
        }
        // Sin su permiso escrito al lado no se ofrece.
        let licencia = texto_json(&pieza["license"]).and_then(super::licencias::abierta)?;
        let url = texto_json(&pieza["url"])
            .filter(|u| u.starts_with(ARCHIVOS) && !u.contains(".."))
            .filter(|u| SearchHit::es_descarga_directa_valida(u))?;
        let mut hit = resultado(
            SourceKind::Incompetech,
            Category::Music,
            format!("Kevin MacLeod - {titulo}"),
        );
        hit.descarga_directa = Some(url.to_owned());
        hit.file_count = Some(1);
        hit.added = pieza["uploaded"].as_str().and_then(fecha);
        hit.source_url = texto_json(&pieza["isrc"])
            .filter(|i| i.bytes().all(|b| b.is_ascii_alphanumeric()))
            .map(|i| format!("https://incompetech.com/music/royalty-free/index.html?isrc={i}"));
        hit.procedencia.autor = Some("Kevin MacLeod (incompetech.com)".to_owned());
        hit.procedencia.licencia = Some(licencia);
        hit.procedencia.licencia_url = texto_json(&pieza["license"]).map(str::to_owned);
        Some(hit)
    });
    Ok(hits.collect())
}

// --------------------------------------------------------------------------------------- Google Fonts

/// El catálogo entero, unas dos mil familias.
pub(crate) const RUTA_GOOGLE_FONTS: &str = "/metadata/fonts";

const FAMILIA: &str = "https://fonts.google.com/specimen/";

pub(crate) fn google_fonts(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    let v = json(sin_guarda(cuerpo), "google fonts")?;
    let Some(familias) = v["familyMetadataList"].as_array() else {
        return Err("google fonts: el catálogo no trae familias".to_owned());
    };
    let palabras = palabras_clave(texto);
    let mut hallados: Vec<(u64, SearchHit)> = familias
        .iter()
        .filter_map(|familia| {
            let nombre = texto_json(&familia["family"])?;
            let lista = |campo: &str| -> Vec<&str> {
                let dato = familia[campo].as_array();
                dato.into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect()
            };
            let clase = texto_json(&familia["category"]).unwrap_or_default();
            let dicho = format!(
                "{nombre} {clase} font {}",
                lista("classifications").join(" ")
            );
            if familia["isOpenSource"].as_bool() != Some(true) || !contiene_todos(&dicho, &palabras)
            {
                return None;
            }
            let mut hit = resultado(
                SourceKind::GoogleFonts,
                Category::Recursos,
                format!("{nombre} · tipografía"),
            );
            hit.category_code = Some(Recurso::Tipografia.id().to_owned());
            hit.source_url = Some(format!("{FAMILIA}{}", encode_component(nombre)));
            hit.added = familia["lastModified"].as_str().and_then(fecha);
            let autores = lista("designers");
            hit.procedencia.autor = (!autores.is_empty()).then(|| autores.join(", "));
            hit.procedencia.licencia_url =
                Some(format!("{FAMILIA}{}/license", encode_component(nombre)));
            Some((familia["popularity"].as_u64().unwrap_or(u64::MAX), hit))
        })
        .collect();
    hallados.sort_by_key(|(puesto, _)| *puesto);
    Ok(hallados.into_iter().take(200).map(|(_, hit)| hit).collect())
}

/// Google pone esto delante de su JSON para que ninguna página lo ejecute.
fn sin_guarda(cuerpo: &str) -> &str {
    cuerpo.strip_prefix(")]}'").unwrap_or(cuerpo)
}

/// Dónde dice Google qué archivos tiene una familia, por la página que la señala.
#[must_use]
pub fn ruta_de_tipografia(pagina: &str) -> Option<String> {
    let familia = pagina.strip_prefix(FAMILIA)?;
    let sana = !familia.is_empty() && !familia.contains(['/', '?', '#', '&']);
    sana.then(|| format!("/download/list?family={familia}"))
}

/// Los archivos de una familia. Si la hay variable basta con ella: lleva todos los grosores.
#[must_use]
pub fn archivos_de_tipografia(cuerpo: &str) -> Vec<Archivo> {
    let Ok(v) = json(sin_guarda(cuerpo), "google fonts") else {
        return Vec::new();
    };
    let todos: Vec<(bool, Archivo)> = v["manifest"]["fileRefs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|archivo| {
            let ruta = texto_json(&archivo["filename"])?;
            let suelta = ruta.strip_prefix("static/");
            let nombre = suelta.unwrap_or(ruta);
            let sano = !nombre.starts_with('.') && !nombre.contains(['/', '\\', ':', '\0']);
            let de_letra = nombre.ends_with(".ttf") || nombre.ends_with(".otf");
            let url = texto_json(&archivo["url"])
                .filter(|u| u.starts_with("https://fonts.gstatic.com/"))
                .filter(|u| SearchHit::es_descarga_directa_valida(u))?;
            (sano && de_letra).then(|| {
                let archivo = Archivo {
                    ruta: nombre.to_owned(),
                    url: url.to_owned(),
                    huella: None,
                    tamano: None,
                };
                (suelta.is_some(), archivo)
            })
        })
        .collect();
    let hay_variable = todos.iter().any(|(suelta, _)| !suelta);
    todos
        .into_iter()
        .filter(|(suelta, _)| !(hay_variable && *suelta))
        .map(|(_, archivo)| archivo)
        .collect()
}

// ---------------------------------------------------------------------------------------- Openclipart

pub(crate) fn ruta_openclipart(texto: &str) -> String {
    format!(
        "/search/feed.json?mode=search&query={}&offset=0",
        encode_component(texto.trim())
    )
}

const DIBUJO: &str = "<div class=\"artwork\"";

/// Todo lo que se publica allí es CC0: lo dice su página de licencia.
pub(crate) fn openclipart(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v = json(cuerpo, "openclipart")?;
    let Some(html) = v["html"].as_str() else {
        return Err("openclipart: respuesta sin dibujos".to_owned());
    };
    let hits = html.split(DIBUJO).skip(1).filter_map(|pieza| {
        let entre = |antes: &str| {
            let resto = &pieza[pieza.find(antes)? + antes.len()..];
            resto.split('"').next().filter(|t| !t.is_empty())
        };
        let id = entre("data-ocal-clip-id=\"").filter(|i| i.bytes().all(|b| b.is_ascii_digit()))?;
        let titulo = desescapar(entre(" alt=\"")?).trim().replace('_', " ");
        if titulo.is_empty() {
            return None;
        }
        let mut hit = resultado(
            SourceKind::Openclipart,
            Category::Recursos,
            format!("{titulo} · dibujo SVG"),
        );
        hit.category_code = Some(Recurso::Ilustracion.id().to_owned());
        hit.descarga_directa = Some(format!("https://openclipart.org/download/{id}"));
        hit.file_count = Some(1);
        hit.source_url = Some(format!("https://openclipart.org/detail/{id}"));
        hit.procedencia.autor = entre("href=\"/artist/").map(str::to_owned);
        hit.procedencia.licencia = Some("CC0-1.0".to_owned());
        hit.procedencia.miniatura = Some(format!("https://openclipart.org/image/200px/{id}"))
            .filter(|u| caratulas::admitida(u));
        Some(hit)
    });
    Ok(hits.collect())
}

/// Cuántos dibujos trae la página y por dónde se sigue.
pub(crate) fn sigue_openclipart(cuerpo: &str) -> Option<(usize, Option<String>)> {
    let v: Value = serde_json::from_str(cuerpo).ok()?;
    let cuantos = v["html"].as_str()?.matches(DIBUJO).count();
    let hay_mas = v["has_more"].as_bool() == Some(true);
    let marca = v["next_offset"].as_u64().filter(|_| hay_mas);
    Some((cuantos, marca.map(|n| n.to_string())))
}

// ------------------------------------------------------------------------------------------ Geofabrik

/// El índice entero, unas quinientas zonas.
pub(crate) const RUTA_GEOFABRIK: &str = "/index-v1-nogeom.json";

/// Mapas de OpenStreetMap por países y regiones, con los nombres en inglés. Los más grandes no los da en `GeoPackage`:
/// de esos se abre su página.
pub(crate) fn geofabrik(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    const CASA: &str = "https://download.geofabrik.de/";
    let v = json(cuerpo, "geofabrik")?;
    let Some(zonas) = v["features"].as_array() else {
        return Err("geofabrik: el índice no trae zonas".to_owned());
    };
    let palabras = palabras_clave(texto);
    let hits = zonas.iter().filter_map(|zona| {
        let zona = &zona["properties"];
        let nombre = texto_json(&zona["name"])?;
        if !contiene_todos(&format!("{nombre} map openstreetmap mapa"), &palabras) {
            return None;
        }
        let url = |cual: &str| {
            texto_json(&zona["urls"][cual])
                .filter(|u| u.starts_with(CASA) && !u.contains(".."))
                .filter(|u| SearchHit::es_descarga_directa_valida(u))
        };
        let paquete = url("gpkg").filter(|u| u.ends_with(".gpkg.zip"));
        // «…/europe/spain/spain-latest.osm.pbf»: la carpeta es su página.
        let pagina = url("pbf")
            .and_then(|u| u.rsplit_once('/'))
            .map(|(carpeta, _)| format!("{carpeta}/"));
        if paquete.is_none() && pagina.is_none() {
            return None;
        }
        let mut hit = resultado(
            SourceKind::Geofabrik,
            Category::Recursos,
            format!("{nombre} · mapa de OpenStreetMap"),
        );
        hit.category_code = Some(Recurso::Mapa.id().to_owned());
        hit.file_count = paquete.map(|_| 1);
        hit.descarga_directa = paquete.map(str::to_owned);
        hit.source_url = pagina;
        hit.procedencia.autor = Some("OpenStreetMap y quienes colaboran en él".to_owned());
        hit.procedencia.licencia = Some("ODbL-1.0".to_owned());
        hit.procedencia.licencia_url =
            Some("https://opendatacommons.org/licenses/odbl/1-0/".to_owned());
        Some(hit)
    });
    Ok(hits.collect())
}
