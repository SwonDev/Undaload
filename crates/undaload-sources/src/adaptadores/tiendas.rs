//! Regalos de las tiendas: juegos completos que ahora mismo se pueden quedar gratis, con la hora a la que
//! se acaban. Se abre la tienda; aquí no se reclama nada ni se piden cuentas.
//!
//! - **Epic Games**: la lista que usa su propia web, sin clave.
//!
//! GOG no está: su aviso de regalo pide una cuenta (401) y su catálogo no dice hasta cuándo dura.

use serde_json::Value;
use undaload_idioma::Idioma;

use crate::caratulas;
use crate::category::Category;
use crate::hit::SearchHit;
use crate::juego::{Encaje, Juego, Permiso, Regalo};
use crate::region;
use crate::source::SourceKind;

use super::comunes::{contiene_todos, fecha, resultado, texto_json};

/// Servidor de los regalos de Epic.
pub const EPIC: &str = "https://store-site-backend-static.ak.epicgames.com";

/// Los regalos de Epic en el país de este Mac: en cada uno son los suyos.
#[must_use]
pub fn ruta_de_epic() -> String {
    let (idioma, pais) = (idioma_de_epic(), region::pais());
    format!("/freeGamesPromotions?locale={idioma}&country={pais}&allowCountries={pais}")
}

fn idioma_de_epic() -> &'static str {
    match undaload_idioma::actual() {
        Idioma::Ingles => "en-US",
        Idioma::Chino => "zh-CN",
        Idioma::Espanol | Idioma::Marcas => "es-ES",
    }
}

/// Lo que no es un juego completo no es un regalo que quedarse.
fn es_parte(titulo: &str) -> bool {
    crate::hit::tokenize(titulo)
        .iter()
        .any(|p| ["demo", "dlc", "prologue", "playtest", "soundtrack"].contains(&p.as_str()))
}

/// ¿Vale para lo que se busca? Sin texto, todos.
fn responde(titulo: &str, texto: &str) -> bool {
    let palabras = crate::rank::palabras_clave(texto);
    contiene_todos(&format!("{titulo} regalo gratis tienda"), &palabras)
}

fn regalo(
    titulo: &str,
    web: String,
    hasta: i64,
    tienda: &'static str,
    caratula: Option<String>,
    encaje: Encaje,
) -> (SearchHit, Juego) {
    let titulo: String = titulo
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    let mut hit = resultado(SourceKind::Tiendas, Category::Games, titulo);
    hit.source_url = Some(web);
    let juego = Juego {
        caratula: caratula.filter(|c| caratulas::admitida(c)),
        permiso: Permiso::EnSuTienda,
        encaje,
        regalo: Some(Regalo { tienda, hasta }),
        ..Juego::default()
    };
    (hit, juego)
}

/// Los regalos de Epic que están abiertos en `ahora`.
pub fn de_epic(cuerpo: &str, texto: &str, ahora: i64) -> Result<Vec<(SearchHit, Juego)>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("epic: {e}"))?;
    let lista = v
        .pointer("/data/Catalog/searchStore/elements")
        .and_then(Value::as_array)
        .ok_or("epic: respuesta sin lista")?;
    Ok(lista
        .iter()
        .filter_map(|e| {
            let titulo = texto_json(&e["title"])?;
            let de_juegos = e["categories"].as_array().is_some_and(|c| {
                let hay = |que: &str| c.iter().any(|c| c["path"].as_str() == Some(que));
                hay("games") && !hay("addons")
            });
            let hasta = vigente(e, ahora)?;
            if !de_juegos || es_parte(titulo) || !responde(titulo, texto) {
                return None;
            }
            let foto = e["keyImages"].as_array().and_then(|fotos| {
                ["OfferImageWide", "DieselStoreFrontWide", "Thumbnail"]
                    .iter()
                    .find_map(|tipo| fotos.iter().find(|f| f["type"].as_str() == Some(tipo)))
                    .and_then(|f| f["url"].as_str())
                    // Su servidor la da ya pequeña.
                    .map(|url| format!("{url}?h=270&resize=1&w=480"))
            });
            // Epic no dice en esta lista para qué sistemas es.
            let mut resultado = regalo(
                titulo,
                web_de_epic(e),
                hasta,
                "Epic Games",
                foto,
                Encaje::NoConsta,
            );
            resultado.0.procedencia.muestras = e["keyImages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|imagen| imagen["url"].as_str())
                .filter(|url| url.starts_with("https://cdn1.epicgames.com/") && url.len() <= 1_500)
                .take(12)
                .map(str::to_owned)
                .collect();
            Some(resultado)
        })
        .collect())
}

/// Cuándo se acaba, si ahora mismo está a cero. Lo anunciado para más adelante no cuenta.
fn vigente(e: &Value, ahora: i64) -> Option<i64> {
    e["promotions"]["promotionalOffers"]
        .as_array()?
        .iter()
        .filter_map(|g| g["promotionalOffers"].as_array())
        .flatten()
        .filter(|o| o["discountSetting"]["discountPercentage"].as_u64() == Some(0))
        .filter_map(|o| {
            let (desde, hasta) = (
                fecha(o["startDate"].as_str()?)?,
                fecha(o["endDate"].as_str()?)?,
            );
            (desde <= ahora && ahora < hasta).then_some(hasta)
        })
        .max()
}

/// La ficha del juego o, si no dice cuál es, la página de los regalos.
fn web_de_epic(e: &Value) -> String {
    let vale = |s: &&str| {
        !s.is_empty() && s.len() <= 120 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    let de = |lista: &Value| {
        lista
            .as_array()
            .and_then(|l| l.iter().find_map(|m| m["pageSlug"].as_str().filter(vale)))
            .map(str::to_owned)
    };
    let propio = e["productSlug"]
        .as_str()
        .map(|s| s.trim_end_matches("/home"))
        .filter(vale)
        .map(str::to_owned);
    de(&e["offerMappings"])
        .or_else(|| de(&e["catalogNs"]["mappings"]))
        .or(propio)
        .map_or_else(
            || {
                format!(
                    "https://store.epicgames.com/{}/free-games",
                    idioma_de_epic()
                )
            },
            |s| format!("https://store.epicgames.com/{}/p/{s}", idioma_de_epic()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epic_da_los_de_su_pais_y_en_su_idioma() {
        let ruta = "/freeGamesPromotions?locale=es-ES&country=ES&allowCountries=ES";
        assert_eq!(ruta_de_epic(), ruta);
        undaload_idioma::con(Idioma::Ingles, || {
            assert!(ruta_de_epic().contains("locale=en-US&country=ES"));
            assert!(web_de_epic(&Value::Null).contains("/en-US/free-games"));
        });
    }

    #[test]
    fn las_tiendas_conservan_solo_capturas_de_sus_respuestas() {
        let epic = r#"{"data":{"Catalog":{"searchStore":{"elements":[
            {"title":"Juego de muestra","categories":[{"path":"games"}],
             "promotions":{"promotionalOffers":[{"promotionalOffers":[
               {"discountSetting":{"discountPercentage":0},"startDate":"2020-01-01T00:00:00Z","endDate":"2030-01-01T00:00:00Z"}
             ]}]},
             "keyImages":[
               {"type":"Thumbnail","url":"https://cdn1.epicgames.com/a/thumb.png"},
               {"type":"OfferImageWide","url":"https://cdn1.epicgames.com/a/wide.jpg"},
               {"type":"DieselStoreFrontWide","url":"https://evil.example/foreign.jpg"}
             ]}
        ]}}}}"#;
        let epic = de_epic(epic, "muestra", 1_766_000_000).expect("respuesta de Epic");
        assert_eq!(epic.len(), 1);
        assert_eq!(
            epic[0].0.procedencia.muestras,
            [
                "https://cdn1.epicgames.com/a/thumb.png",
                "https://cdn1.epicgames.com/a/wide.jpg"
            ]
        );
    }
}
