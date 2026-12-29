//! Open Library (`openlibrary.org/search.json`): libros públicos, en el idioma que diga [`super::lenguas`],
//! que disponen de identificador `ia` en Internet Archive (enlaza el `.torrent` oficial).
//!
//! Open Library cuenta obras: sus idiomas son los de todas sus ediciones, y sus ejemplares, los de todas, también los que
//! solo se prestan. Cuál se da y en qué idioma está lo dice Internet Archive, que los guarda.

use serde_json::Value;

use crate::category::Category;
use crate::hit::{SearchHit, parse_quality};
use crate::idioma::Idioma;
use crate::magnet::encode_component;
use crate::net::client::es_url_http;
use crate::rank;
use crate::source::SourceKind;

use super::lenguas;

/// Ruta de búsqueda en Open Library. `ebook_access:public` va en la
/// consulta: sin él las 30 primeras fichas casi nunca tienen un libro que se pueda bajar.
pub(crate) fn ruta_busqueda(texto: &str) -> String {
    let consulta = format!("{} ebook_access:public", texto.trim());
    let q = encode_component(consulta.trim());
    let en_su_idioma = lenguas::la_exigida(SourceKind::OpenLibrary);
    format!(
        "/search.json?q={q}{en_su_idioma}&fields=key,title,author_name,first_publish_year,ia,ebook_access,language&limit=30"
    )
}

/// Los ejemplares de una obra. No se le pide cuál es el de cada edición: con eso tarda más de diez segundos y casi siempre
/// contesta un error 503.
fn suyos(doc: &Value) -> impl Iterator<Item = &str> {
    let ids = doc["ia"].as_array().into_iter().flatten();
    ids.filter_map(Value::as_str).filter(|id| {
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    })
}

/// Por qué ejemplares falta preguntar a Internet Archive. Primero, por los dos primeros de cada obra; con eso contestado, por
/// los demás de las que están en el idioma que se busca, si no ha salido uno suyo.
#[must_use]
pub fn ejemplares(cuerpo: &str) -> Vec<String> {
    /// Con más de sesenta y pico, Internet Archive contesta un error 400.
    const DE_UNA_VEZ: usize = 60;
    const LOS_PRIMEROS: usize = 2;
    let v: Value = serde_json::from_str(cuerpo).unwrap_or_default();
    let obras: Vec<&Value> = v["docs"].as_array().into_iter().flatten().collect();
    let publicas = obras.into_iter().filter(|d| d["ebook_access"] == "public");
    let dichos = &v["ejemplares"];
    let mut quedan: Vec<Vec<&str>> = if dichos.is_null() {
        let primeros = publicas.map(|d| suyos(d).take(LOS_PRIMEROS).collect());
        primeros.collect()
    } else {
        let en_el_suyo = |v: &Value| lenguas::es_la_de_ahora(lenguas::declarado(&v["language"]));
        publicas
            .filter(|d| {
                en_el_suyo(d) && !el_que_se_da(d, dichos).is_some_and(|(_, e)| en_el_suyo(e))
            })
            .map(|d| suyos(d).filter(|id| dichos.get(*id).is_none()).collect())
            .collect()
    };
    // Uno de cada obra por turno: la primera puede tener cientos.
    let mut ids: Vec<String> = Vec::new();
    while ids.len() < DE_UNA_VEZ && quedan.iter().any(|q| !q.is_empty()) {
        for suyos in quedan.iter_mut().filter(|q| !q.is_empty()) {
            let id = suyos.remove(0).to_owned();
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    ids.truncate(DE_UNA_VEZ);
    ids
}

/// Lo que se le pregunta de ellos a Internet Archive.
#[must_use]
pub fn ruta_de_ejemplares(ids: &[String]) -> String {
    let q = encode_component(&format!("identifier:({})", ids.join(" OR ")));
    format!(
        "/advancedsearch.php?q={q}&fl%5B%5D=identifier&fl%5B%5D=language&fl%5B%5D=title&fl%5B%5D=access-restricted-item&rows={}&output=json",
        ids.len()
    )
}

/// La respuesta de Open Library con lo que ha contestado Internet Archive de sus ejemplares. Si no se entiende, como estaba.
#[must_use]
pub fn con_sus_ejemplares(cuerpo: String, dicho: &str) -> String {
    let dicho: Value = serde_json::from_str(dicho).unwrap_or_default();
    let (Some(ellos), Ok(mut v)) = (
        dicho["response"]["docs"].as_array(),
        serde_json::from_str::<Value>(&cuerpo),
    ) else {
        return cuerpo;
    };
    let por_id = ellos
        .iter()
        .filter_map(|e| Some((e["identifier"].as_str()?.to_owned(), e.clone())));
    let mut todos = v["ejemplares"].as_object().cloned().unwrap_or_default();
    todos.extend(por_id);
    v["ejemplares"] = Value::Object(todos);
    v.to_string()
}

/// El ejemplar que se da y lo que se sabe de él, de los que se pueden bajar: uno en el idioma que se busca; si no lo hay, uno
/// que esté en un solo idioma, y si no, el primero.
fn el_que_se_da<'a>(doc: &'a Value, dichos: &'a Value) -> Option<(&'a str, &'a Value)> {
    let primero = (suyos(doc).next()?, &Value::Null);
    let se_bajan: Vec<(&str, &Value)> = suyos(doc)
        .filter_map(|id| Some((id, dichos.get(id)?)))
        .filter(|(_, d)| d["access-restricted-item"] != "true")
        .collect();
    let idioma = |d: &Value| lenguas::declarado(&d["language"]);
    let elegido = se_bajan
        .iter()
        .find(|(_, d)| lenguas::es_la_de_ahora(idioma(d)))
        .or_else(|| se_bajan.iter().find(|(_, d)| idioma(d).0 != Idioma::NoDice))
        .or(se_bajan.first());
    Some(elegido.copied().unwrap_or(primero))
}

/// Parsea `docs[]` de Open Library; solo incluye obras de acceso público con torrent en Archive.org.
pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("openlibrary: {e}"))?;
    let Some(docs) = v["docs"].as_array() else {
        return Err("openlibrary: respuesta sin docs".to_owned());
    };
    let mut hits = Vec::new();
    for doc in docs {
        let acceso = doc["ebook_access"].as_str().unwrap_or("");
        if acceso != "public" {
            continue;
        }
        let Some((ia_id, ejemplar)) = el_que_se_da(doc, &v["ejemplares"]) else {
            continue;
        };
        // Del ejemplar, y no de la obra: si no lo dice, no consta.
        let (idioma, lengua) = lenguas::declarado(&ejemplar["language"]);
        let Some(titulo_base) = doc["title"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        // Una traducción se llama de otra manera: «Vingt mille lieues sous les mers» no es como se llama la española.
        let titulo_base = ejemplar["title"]
            .as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty() && lenguas::es_la_de_ahora((idioma, lengua)))
            .filter(|t| {
                let de_la_obra = rank::palabras_clave(titulo_base);
                let suyas = rank::palabras_clave(t);
                !de_la_obra.is_empty() && !suyas.iter().any(|p| de_la_obra.contains(p))
            })
            .unwrap_or(titulo_base);
        let ia_enc = encode_component(ia_id);
        let torrent_url = format!("https://archive.org/download/{ia_enc}/{ia_enc}_archive.torrent");
        if !es_url_http(&torrent_url) {
            continue;
        }
        let autor = doc["author_name"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let title = match autor {
            Some(a) => format!("{titulo_base} — {a}"),
            None => titulo_base.to_owned(),
        };
        let source_url = doc["key"]
            .as_str()
            .filter(|k| k.starts_with('/'))
            .map(|k| format!("https://openlibrary.org{k}"));
        let quality = Some(parse_quality(&title));
        hits.push(SearchHit {
            title,
            source: SourceKind::OpenLibrary,
            category: Category::Libros,
            category_code: Some("ebook".to_owned()),
            infohash: None,
            magnet: None,
            torrent_url: Some(torrent_url),
            descarga_directa: None,
            idioma,
            trackers: vec![],
            size: None,
            seeders: None,
            leechers: None,
            file_count: None,
            grabs: None,
            added: None,
            imdb_id: None,
            sha256s: vec![],
            quality,
            source_url,
            private: false,
            trusted: Some(true),
            tambien_en: vec![],
            video: None,
            procedencia: crate::procedencia::Procedencia {
                autor: autor.map(str::to_owned),
                lengua,
                ..Default::default()
            },
        });
    }
    Ok(hits)
}

#[cfg(test)]
mod pruebas {
    use serde_json::json;
    use undaload_idioma::Idioma as De;

    use super::*;

    /// Una obra en trece idiomas, según Open Library, con el ejemplar francés delante.
    const VERNE: &str = r#"{"docs":[{"key":"/works/OL1W","title":"Vingt mille lieues sous les mers",
        "author_name":["Jules Verne"],"ebook_access":"public","language":["fre","eng","spa"],
        "ia":["vingtmille00vern","cihm_1","leguas_prestado","leguas_libre","leagues_libre","sin_idioma"]}]}"#;

    fn dicho(sin: &[&str]) -> String {
        let todos = [
            json!({"identifier":"vingtmille00vern","language":"fre","title":"Vingt mille lieues"}),
            json!({"identifier":"cihm_1","language":"fre","title":"Vingt mille lieues"}),
            json!({"identifier":"leguas_prestado","language":"spa","title":"Veinte mil leguas","access-restricted-item":"true"}),
            json!({"identifier":"leguas_libre","language":"Spanish","title":"Veinte mil leguas de viaje submarino"}),
            json!({"identifier":"leagues_libre","language":["eng"],"title":"Twenty thousand leagues under the sea"}),
            json!({"identifier":"sin_idioma","title":"Leguas"}),
        ];
        let quedan: Vec<_> = todos
            .into_iter()
            .filter(|e| !sin.iter().any(|s| e["identifier"] == *s))
            .collect();
        json!({"response":{"docs":quedan}}).to_string()
    }

    /// El título, el ejemplar y el idioma de lo que sale.
    fn sale(cuerpo: &str) -> (String, String, Idioma, Option<&'static str>) {
        let hit = parse(cuerpo).expect("se lee").remove(0);
        let url = hit.torrent_url.expect("se baja");
        let id = url.rsplit('/').nth(1).unwrap_or_default().to_owned();
        (hit.title, id, hit.idioma, hit.procedencia.lengua)
    }

    #[test]
    fn se_da_el_ejemplar_en_el_idioma_que_se_busca() {
        let entero = || con_sus_ejemplares(VERNE.to_owned(), &dicho(&[]));
        for (app, titulo, id, idioma) in [
            (
                De::Espanol,
                "Veinte mil leguas de viaje submarino — Jules Verne",
                "leguas_libre",
                Idioma::Castellano,
            ),
            (
                De::Ingles,
                "Twenty thousand leagues under the sea — Jules Verne",
                "leagues_libre",
                Idioma::Ingles,
            ),
        ] {
            let hay = undaload_idioma::con(app, || sale(&entero()));
            assert_eq!(hay, (titulo.to_owned(), id.to_owned(), idioma, None));
        }
    }

    #[test]
    fn sin_ninguno_en_el_suyo_se_dice_el_del_que_se_baja() {
        // El español solo se presta: no se puede dar.
        let cuerpo = con_sus_ejemplares(VERNE.to_owned(), &dicho(&["leguas_libre"]));
        assert_eq!(
            sale(&cuerpo),
            (
                "Vingt mille lieues sous les mers — Jules Verne".to_owned(),
                "vingtmille00vern".to_owned(),
                Idioma::Otro,
                Some("fr")
            )
        );
        // Internet Archive no contesta, o no dice el idioma: no consta.
        assert_eq!(sale(VERNE).2, Idioma::NoDice);
        let otros = [
            "vingtmille00vern",
            "cihm_1",
            "leguas_libre",
            "leagues_libre",
        ];
        let cuerpo = con_sus_ejemplares(VERNE.to_owned(), &dicho(&otros));
        assert_eq!(
            (sale(&cuerpo).1, sale(&cuerpo).2),
            ("sin_idioma".to_owned(), Idioma::NoDice)
        );
        assert_eq!(con_sus_ejemplares(VERNE.to_owned(), "mal"), VERNE);
    }

    #[test]
    fn se_pregunta_por_pocos_y_despues_por_los_que_hagan_falta() {
        let primeros = ejemplares(VERNE);
        assert_eq!(primeros, ["vingtmille00vern", "cihm_1"]);
        let ruta = ruta_de_ejemplares(&primeros);
        assert!(ruta.contains("identifier%3A%28vingtmille00vern%20OR%20cihm_1%29"));
        // Open Library dice que la hay en español y ninguno de los dos lo está.
        let demas = [
            "leguas_prestado",
            "leguas_libre",
            "leagues_libre",
            "sin_idioma",
        ];
        let cuerpo = con_sus_ejemplares(VERNE.to_owned(), &dicho(&demas));
        assert_eq!(ejemplares(&cuerpo), demas);
        let cuerpo = con_sus_ejemplares(cuerpo, &dicho(&["cihm_1"]));
        assert_eq!(sale(&cuerpo).1, "leguas_libre");
        assert!(ejemplares(&cuerpo).is_empty(), "ya ha salido el suyo");
        // En chino no la hay: no se pregunta por más.
        let en_chino = undaload_idioma::con(De::Chino, || {
            ejemplares(&con_sus_ejemplares(VERNE.to_owned(), &dicho(&demas)))
        });
        assert!(en_chino.is_empty());
        assert!(ejemplares("{}").is_empty() && ejemplares("mal").is_empty());
        // Ni la que tiene cientos deja sin sitio a las demás, ni se pide lo que hace fallar a Open Library.
        let muchos: Vec<String> = (0..200).map(|n| format!("\"a{n}\"")).collect();
        let dos = format!(
            r#"{{"ejemplares":{{}},"docs":[{{"ebook_access":"public","language":["spa"],"ia":[{}]}},
                {{"ebook_access":"public","language":["spa"],"ia":["b0","b1"]}}]}}"#,
            muchos.join(",")
        );
        let ids = ejemplares(&dos);
        assert_eq!(
            (ids.len(), &ids[..4]),
            (60, &["a0", "b0", "a1", "b1"].map(str::to_owned)[..])
        );
        assert!(!ruta_busqueda("leguas").contains("editions"));
    }
}
