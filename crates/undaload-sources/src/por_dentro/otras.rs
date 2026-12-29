//! Las fuentes que lo cuentan todo en una respuesta, o en dos: qué se les pide y cómo se lee.

use serde_json::Value;

use super::{PorDentro, Publicada, Que, Resena, llano};
use crate::adaptadores::comunes::fecha;
use crate::explorar::Escrito;
use crate::hit::SearchHit;
use crate::source::SourceKind;

const ETIQUETAS: usize = 12;
const ARCHIVOS: usize = 200;
const COMENTARIOS: usize = 12;
const IMAGENES: usize = 12;
const VERSIONES: usize = 8;

/// Las direcciones que hay que pedir para saber de él, la principal delante; ninguna si esa fuente no da más.
#[must_use]
pub fn direcciones(hit: &SearchHit) -> Vec<String> {
    de_su_pagina(hit).unwrap_or_default()
}

fn de_su_pagina(hit: &SearchHit) -> Option<Vec<String>> {
    let web = hit.source_url.as_deref()?;
    // Lo que va en la dirección es un nombre o un número: nada que lleve a otra parte.
    let limpio = |s: &str| {
        !s.is_empty()
            && s.len() <= 120
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.!".contains(&b))
            && !s.starts_with('.')
    };
    let tras = |casa: &str| {
        let id = web.strip_prefix(casa)?.split(['/', '?', '#']).next()?;
        limpio(id).then(|| id.to_owned())
    };
    Some(match hit.source {
        SourceKind::PeerTube => {
            let ficha = crate::adaptadores::url_ficha(web)?;
            let comentarios = format!("{ficha}/comment-threads?count={COMENTARIOS}");
            vec![ficha, comentarios]
        }
        SourceKind::Zenodo => {
            vec![format!(
                "https://zenodo.org/api/records/{}",
                tras("https://zenodo.org/records/")?
            )]
        }
        SourceKind::Modrinth => {
            let ruta = web.strip_prefix("https://modrinth.com/")?;
            let id = ruta.split('/').nth(1).filter(|s| limpio(s))?;
            let casa = format!("https://api.modrinth.com/v2/project/{id}");
            let versiones = format!("{casa}/version?limit={VERSIONES}");
            vec![casa, versiones]
        }
        SourceKind::OpenLibrary => {
            let obra = tras("https://openlibrary.org/works/")?;
            vec![
                format!("https://openlibrary.org/works/{obra}.json"),
                format!("https://openlibrary.org/works/{obra}/ratings.json"),
            ]
        }
        SourceKind::EuropePmc => {
            let ruta = web.strip_prefix("https://europepmc.org/article/")?;
            let (clase, id) = ruta
                .split_once('/')
                .filter(|(c, i)| limpio(c) && limpio(i))?;
            vec![format!(
                "https://www.ebi.ac.uk/europepmc/webservices/rest/search?query=EXT_ID:{id}%20AND%20SRC:{clase}\
                 &format=json&pageSize=1&resultType=core"
            )]
        }
        SourceKind::Met => {
            let id = tras("https://www.metmuseum.org/art/collection/search/")?;
            vec![format!(
                "https://collectionapi.metmuseum.org/public/collection/v1/objects/{id}"
            )]
        }
        SourceKind::PolyHaven => {
            vec![format!(
                "https://api.polyhaven.com/info/{}",
                tras("https://polyhaven.com/a/")?
            )]
        }
        // Sus nombres llevan de todo, ya escrito como va en una dirección.
        SourceKind::Nasa => {
            let id = web.strip_prefix("https://images.nasa.gov/details/")?;
            en_una_direccion(id)
                .then(|| vec![format!("https://images-api.nasa.gov/search?nasa_id={id}")])?
        }
        SourceKind::WikimediaCommons => {
            let archivo = web.strip_prefix("https://commons.wikimedia.org/wiki/File:")?;
            en_una_direccion(archivo).then(|| {
                vec![format!(
                    "https://commons.wikimedia.org/w/api.php?action=query&prop=imageinfo&iiprop=extmetadata&format=json\
                     &titles=File:{archivo}"
                )]
            })?
        }
        _ => return None,
    })
}

/// ¿Sigue siendo un solo nombre dentro de una dirección, sin nada que la cambie?
fn en_una_direccion(nombre: &str) -> bool {
    !nombre.is_empty()
        && nombre.len() <= 600
        && nombre
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.~%!'(),:*".contains(&b))
}

/// Lee lo que han contestado, en el orden de [`direcciones`]. Lo que no ha llegado va vacío.
#[must_use]
pub fn leer(kind: SourceKind, hay: &[Value]) -> PorDentro {
    let v = hay.first().unwrap_or(&Value::Null);
    let otra = hay.get(1).unwrap_or(&Value::Null);
    match kind {
        SourceKind::PeerTube => peertube(v, otra),
        SourceKind::Zenodo => zenodo(v),
        SourceKind::Modrinth => modrinth(v, otra),
        SourceKind::OpenLibrary => openlibrary(v, otra),
        SourceKind::EuropePmc => europepmc(v),
        SourceKind::Met => met(v),
        SourceKind::PolyHaven => polyhaven(v),
        SourceKind::Nasa => nasa(v),
        SourceKind::WikimediaCommons => commons(v),
        _ => PorDentro::default(),
    }
}

fn lista(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn palabras(v: &Value) -> Vec<String> {
    lista(v)
        .filter_map(Value::as_str)
        .map(|t| llano(t, 40))
        .filter(|t| !t.is_empty())
        .take(ETIQUETAS)
        .collect()
}

/// Los datos que digan algo, con su nombre.
fn datos(de: impl IntoIterator<Item = (&'static str, String)>) -> Vec<(&'static str, String)> {
    de.into_iter().filter(|(_, v)| !v.is_empty()).collect()
}

fn dice(v: &Value) -> String {
    v.as_str().map(|t| llano(t, 200)).unwrap_or_default()
}

fn cuantas(v: &Value) -> String {
    v.as_u64()
        .filter(|n| *n > 0)
        .map_or_else(String::new, |n| n.to_string())
}

fn peertube(v: &Value, comentarios: &Value) -> PorDentro {
    PorDentro {
        textos: vec![(
            Que::Cuenta,
            Escrito::de_markdown(v["description"].as_str().unwrap_or_default()),
        )],
        etiquetas: palabras(&v["tags"]),
        datos: datos([
            ("Canal", dice(&v["channel"]["displayName"])),
            ("Reproducciones", cuantas(&v["views"])),
            ("Me gusta", cuantas(&v["likes"])),
        ]),
        resenas: lista(&comentarios["data"])
            .filter(|c| {
                c["isDeleted"] != Value::Bool(true) && c["heldForReview"] != Value::Bool(true)
            })
            .filter_map(|c| {
                let texto = llano(c["text"].as_str()?, 1_200);
                (!texto.is_empty()).then(|| Resena {
                    quien: dice(&c["account"]["displayName"]),
                    nota: None,
                    titulo: String::new(),
                    texto,
                    fecha: c["createdAt"].as_str().and_then(fecha),
                })
            })
            .take(COMENTARIOS)
            .collect(),
        ..PorDentro::default()
    }
}

fn zenodo(v: &Value) -> PorDentro {
    let m = &v["metadata"];
    let autores: Vec<String> = lista(&m["creators"])
        .map(|c| dice(&c["name"]))
        .take(6)
        .collect();
    PorDentro {
        textos: vec![(
            Que::Cuenta,
            Escrito::de_html(m["description"].as_str().unwrap_or_default()),
        )],
        etiquetas: palabras(&m["keywords"]),
        archivos: lista(&v["files"])
            .filter_map(|f| Some((llano(f["key"].as_str()?, 200), f["size"].as_u64())))
            .take(ARCHIVOS)
            .collect(),
        datos: datos([
            ("Autor", autores.join("; ")),
            ("Versión", dice(&m["version"])),
            ("Visitas", cuantas(&v["stats"]["unique_views"])),
            ("Se ha descargado", cuantas(&v["stats"]["unique_downloads"])),
        ]),
        ..PorDentro::default()
    }
}

fn modrinth(v: &Value, versiones: &Value) -> PorDentro {
    let juego: Vec<&str> = lista(&v["game_versions"])
        .filter_map(Value::as_str)
        .collect();
    let desde_hasta = match juego.as_slice() {
        [] => String::new(),
        [una] => (*una).to_owned(),
        [primera, .., ultima] => format!("{primera} – {ultima}"),
    };
    PorDentro {
        textos: vec![(
            Que::Cuenta,
            Escrito::de_markdown(v["body"].as_str().unwrap_or_default()),
        )],
        etiquetas: palabras(&v["categories"]),
        imagenes: lista(&v["gallery"])
            .filter_map(|g| g["url"].as_str())
            .filter(|u| u.starts_with("https://cdn.modrinth.com/data/"))
            .map(str::to_owned)
            .take(IMAGENES)
            .collect(),
        versiones: lista(versiones)
            .filter_map(|x| {
                let archivos: Vec<&Value> = lista(&x["files"]).collect();
                let suyo = archivos
                    .iter()
                    .find(|f| f["primary"] == Value::Bool(true))
                    .or(archivos.first());
                Some(Publicada {
                    nombre: llano(x["name"].as_str()?, 80),
                    fecha: x["date_published"].as_str().and_then(fecha),
                    tamano: suyo.and_then(|f| f["size"].as_u64()),
                    novedades: Escrito::de_markdown(x["changelog"].as_str().unwrap_or_default()),
                    de_prueba: x["version_type"] != "release",
                })
            })
            .take(VERSIONES)
            .collect(),
        datos: datos([
            ("Minecraft", desde_hasta),
            ("Funciona con", palabras(&v["loaders"]).join(", ")),
            ("Se ha descargado", cuantas(&v["downloads"])),
            ("Lo siguen", cuantas(&v["followers"])),
        ]),
        ..PorDentro::default()
    }
}

fn openlibrary(v: &Value, notas: &Value) -> PorDentro {
    let cuenta = match &v["description"] {
        Value::String(s) => s.as_str(),
        otro => otro["value"].as_str().unwrap_or_default(),
    };
    let media = notas["summary"]["average"]
        .as_f64()
        .filter(|n| (1.0..=5.0).contains(n));
    let votos = notas["summary"]["count"].as_u64().unwrap_or_default();
    PorDentro {
        textos: vec![(Que::DeQueVa, Escrito::de_markdown(cuenta))],
        etiquetas: palabras(&v["subjects"]),
        nota: media.map(|m| (m as f32, votos as usize)),
        datos: datos([
            ("Lugares", palabras(&v["subject_places"]).join(", ")),
            ("Personajes", palabras(&v["subject_people"]).join(", ")),
            ("Época", palabras(&v["subject_times"]).join(", ")),
            (
                "Valoración",
                media.map_or_else(String::new, |m| format!("{m:.1}").replace('.', ",") + "/5"),
            ),
        ]),
        ..PorDentro::default()
    }
}

fn europepmc(v: &Value) -> PorDentro {
    let r = &v["resultList"]["result"][0];
    PorDentro {
        textos: vec![(
            Que::DeQueVa,
            Escrito::de_html(r["abstractText"].as_str().unwrap_or_default()),
        )],
        etiquetas: palabras(&r["keywordList"]["keyword"]),
        datos: datos([
            ("Autor", dice(&r["authorString"])),
            ("Revista", dice(&r["journalInfo"]["journal"]["title"])),
            ("Citado", cuantas(&r["citedByCount"])),
            ("DOI", dice(&r["doi"])),
        ]),
        ..PorDentro::default()
    }
}

fn met(v: &Value) -> PorDentro {
    let todas = std::iter::once(&v["primaryImage"]).chain(lista(&v["additionalImages"]));
    PorDentro {
        imagenes: todas
            .filter_map(Value::as_str)
            .filter(|u| u.starts_with("https://images.metmuseum.org/"))
            // La de la pantalla: el original pesa decenas de megas.
            .map(|u| u.replace("/original/", "/web-large/"))
            .take(IMAGENES)
            .collect(),
        etiquetas: lista(&v["tags"])
            .map(|t| dice(&t["term"]))
            .filter(|t| !t.is_empty())
            .take(ETIQUETAS)
            .collect(),
        datos: datos([
            ("Fecha", dice(&v["objectDate"])),
            ("Técnica", dice(&v["medium"])),
            ("Medidas", dice(&v["dimensions"])),
            ("Autor", dice(&v["artistDisplayName"])),
            ("Sobre el autor", dice(&v["artistDisplayBio"])),
            ("Sala", dice(&v["department"])),
            ("Procede de", dice(&v["creditLine"])),
        ]),
        ..PorDentro::default()
    }
}

fn polyhaven(v: &Value) -> PorDentro {
    let autores: Vec<String> = v["authors"]
        .as_object()
        .map(|a| a.keys().map(|k| llano(k, 60)).collect())
        .unwrap_or_default();
    PorDentro {
        textos: vec![(
            Que::Cuenta,
            Escrito::de_markdown(v["description"].as_str().unwrap_or_default()),
        )],
        etiquetas: palabras(&v["tags"]),
        datos: datos([
            ("Autor", autores.join(", ")),
            ("Se ha descargado", cuantas(&v["download_count"])),
        ]),
        ..PorDentro::default()
    }
}

fn nasa(v: &Value) -> PorDentro {
    let d = &v["collection"]["items"][0]["data"][0];
    PorDentro {
        textos: vec![(
            Que::Cuenta,
            Escrito::de_html(d["description"].as_str().unwrap_or_default()),
        )],
        etiquetas: palabras(&d["keywords"]),
        datos: datos([
            ("Lugares", dice(&d["location"])),
            (
                "Colección",
                palabras(&d["album"]).join(", ").replace('_', " "),
            ),
        ]),
        ..PorDentro::default()
    }
}

fn commons(v: &Value) -> PorDentro {
    let pagina = v["query"]["pages"]
        .as_object()
        .and_then(|p| p.values().next())
        .unwrap_or(&Value::Null);
    let m = &pagina["imageinfo"][0]["extmetadata"];
    let de = |cual: &str| m[cual]["value"].as_str().unwrap_or_default();
    // La fecha lleva detrás, escondida, la misma para las máquinas.
    let fecha = de("DateTimeOriginal").split('<').next().unwrap_or_default();
    PorDentro {
        textos: vec![(Que::Cuenta, Escrito::de_html(de("ImageDescription")))],
        datos: datos([("Fecha", llano(fecha, 60))]),
        ..PorDentro::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::category::Category;

    const REALES: &str = include_str!("../../tests/fixtures/por_dentro_otras.json");

    fn hit(source: SourceKind, web: &str) -> SearchHit {
        let mut h = crate::adaptadores::resultado(source, Category::Otros, "x".to_owned());
        h.source_url = Some(web.to_owned());
        h
    }

    /// Respuestas de verdad, recortadas, del 28 de diciembre de 2026.
    #[test]
    fn cada_una_se_lee_como_contesta() {
        let v: Value = serde_json::from_str(REALES).unwrap();
        let de = |k, cuales: &[&str]| {
            let hay: Vec<Value> = cuales.iter().map(|c| v[*c].clone()).collect();
            leer(k, &hay)
        };
        let p = de(SourceKind::Modrinth, &["modrinth", "modrinth_versiones"]);
        assert!(
            !p.imagenes.is_empty() && p.versiones.len() == 2 && !p.versiones[0].novedades.vacio()
        );
        assert!(p.datos.iter().any(|(n, _)| *n == "Minecraft"));
        let p = de(SourceKind::PeerTube, &["peertube", "peertube_comentarios"]);
        assert!(!p.textos[0].1.vacio() && !p.resenas.is_empty());
        let p = de(SourceKind::Zenodo, &["zenodo"]);
        assert!(!p.archivos.is_empty() && p.datos.iter().any(|(n, _)| *n == "Autor"));
        let p = de(
            SourceKind::OpenLibrary,
            &["openlibrary", "openlibrary_notas"],
        );
        assert!(p.nota.is_some_and(|(n, votos)| n > 3.9 && votos == 124) && !p.textos[0].1.vacio());
        let p = de(SourceKind::EuropePmc, &["europepmc"]);
        assert!(!p.textos[0].1.vacio());
        let p = de(SourceKind::Met, &["met"]);
        assert!(p.imagenes.len() > 1 && p.imagenes.iter().all(|u| u.contains("/web-large/")));
        assert!(p.datos.contains(&("Técnica", "Oil on canvas".to_owned())));
        let p = de(SourceKind::Nasa, &["nasa"]);
        assert!(!p.textos[0].1.vacio() && p.etiquetas.contains(&"Saturn".to_owned()));
        assert_eq!(p.datos, [("Colección", "Artemis I".to_owned())]);
        let p = de(SourceKind::WikimediaCommons, &["commons"]);
        assert!(!p.textos[0].1.vacio());
        assert_eq!(p.datos, [("Fecha", "7 December 1972".to_owned())]);
        let p = de(SourceKind::PolyHaven, &["polyhaven"]);
        assert!(p.datos.contains(&("Autor", "Sergej Majboroda".to_owned())));
    }

    #[test]
    fn lo_que_no_llega_no_deja_huecos() {
        for k in [
            SourceKind::PeerTube,
            SourceKind::Met,
            SourceKind::Modrinth,
            SourceKind::OpenLibrary,
        ] {
            let p = leer(k, &[]);
            assert!(p.datos.is_empty() && p.imagenes.is_empty() && p.etiquetas.is_empty());
            assert!(p.textos.iter().all(|(_, e)| e.vacio()));
        }
    }
}
