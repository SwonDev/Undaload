//! Una lista de resultados dentro de un JSON que no se conoce: dónde está y cómo se llama cada cosa.

use serde_json::Value;

use super::pagina::MAX_FILAS;

/// Objetos y listas que se miran como mucho.
const MAX_NODOS: usize = 200_000;
/// Letras que suman los caminos hasta ellos: cada uno repite el de quien lo lleva dentro.
const MAX_LETRAS: usize = 8 * 1024 * 1024;
const MAX_HONDO: usize = 12;

const TITULOS: [&str; 9] = [
    "title",
    "titles",
    "titulo",
    "título",
    "name",
    "nombre",
    "label",
    "filename",
    "display_name",
];
const FICHAS: [&str; 15] = [
    "link",
    "url",
    "href",
    "permalink",
    "enlace",
    "html_url",
    "page",
    "page_url",
    "details",
    "detail_url",
    "guid",
    "uri",
    "uri_s",
    "foreign_landing_url",
    "id",
];
const BAJADAS: [&str; 14] = [
    "magnet",
    "magnet_url",
    "magneturl",
    "magnet_link",
    "torrent",
    "torrent_url",
    "torrent_link",
    "download",
    "download_url",
    "downloadurl",
    "download_link",
    "file_url",
    "file",
    "enclosure",
];
const DOIS: [&str; 3] = ["doi", "identifier", "dc:identifier"];
const HUELLAS: [&str; 5] = ["infohash", "info_hash", "infohash_v1", "btih", "hash"];
const TAMANOS: [&str; 7] = [
    "size",
    "size_bytes",
    "bytes",
    "filesize",
    "file_size",
    "length",
    "tamano",
];
const FECHAS: [&str; 9] = [
    "date",
    "added",
    "created_at",
    "created",
    "published",
    "published_at",
    "pubdate",
    "upload_date",
    "fecha",
];
const SEMILLAS: [&str; 4] = ["seeders", "seeds", "seeder", "se"];
const SANGUIJUELAS: [&str; 4] = ["leechers", "leeches", "leecher", "le"];

/// Un catálogo OPDS 2 en la forma de los demás: el título de cada publicación va un piso más abajo, y sus enlaces dicen
/// para qué son.
pub(super) fn de_opds(v: &Value) -> Option<Vec<Dato>> {
    let publicaciones = v.get("publications")?.as_array()?;
    let uno = |p: &Value| {
        let ficha = p.get("metadata")?;
        let titulo = super::pagina::limpio(ficha.get("title").and_then(una_lengua)?);
        let (mut suya, mut bajadas) = (None, Vec::new());
        for l in p.get("links")?.as_array()?.iter().take(40) {
            let Some(href) = l.get("href").and_then(Value::as_str) else {
                continue;
            };
            let rels: Vec<&str> = match l.get("rel") {
                Some(Value::String(r)) => vec![r],
                Some(Value::Array(r)) => r.iter().filter_map(Value::as_str).collect(),
                _ => Vec::new(),
            };
            // Comprar, pedir prestado o suscribirse no es bajarlo.
            let libre = |r: &&str| {
                [
                    "http://opds-spec.org/acquisition",
                    "http://opds-spec.org/acquisition/open-access",
                ]
                .contains(r)
            };
            let de_pago = l.pointer("/properties/price").is_some();
            if rels.iter().any(libre) && !de_pago {
                bajadas.push(href.to_owned());
            } else if suya.is_none() && rels.iter().any(|r| ["self", "alternate"].contains(r)) {
                suya = Some(href.to_owned());
            }
        }
        let fecha = |n: &str| ficha.get(n).and_then(Value::as_str).map(str::to_owned);
        Some(Dato {
            titulo: titulo.chars().take(300).collect(),
            ficha: suya,
            bajadas,
            fecha: fecha("published").or_else(|| fecha("modified")),
            ..Dato::default()
        })
    };
    Some(
        publicaciones
            .iter()
            .take(MAX_FILAS)
            .filter_map(uno)
            .collect(),
    )
}

/// Un texto, o el primero si viene en varias lenguas.
fn una_lengua(v: &Value) -> Option<&str> {
    v.as_str()
        .or_else(|| v.as_object()?.values().find_map(Value::as_str))
}

/// Dónde está: el camino hasta la lista y, dentro de cada uno, hasta su título.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Lugar {
    /// En la forma de un puntero de JSON: «/response/docs».
    pub lista: String,
    pub titulo: String,
}

/// Un resultado, tal como viene.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dato {
    pub titulo: String,
    pub ficha: Option<String>,
    pub bajadas: Vec<String>,
    pub huella: Option<String>,
    pub tamano: Option<u64>,
    pub fecha: Option<String>,
    pub semillas: Option<u64>,
    pub sanguijuelas: Option<u64>,
}

/// Lo que queda por mirar, con su camino y a qué hondura está. Los topes se miran al apuntar: lo escribe cualquiera.
#[derive(Default)]
struct PorVer<'a> {
    pila: Vec<(String, &'a Value, usize)>,
    apuntados: usize,
    letras: usize,
}

impl<'a> PorVer<'a> {
    /// Apunta lo que hay en `clave`, si puede llevar una lista dentro y cabe.
    fn apuntar(&mut self, camino: &str, clave: &str, v: &'a Value, hondo: usize) {
        let largo = camino.len() + clave.len() + 1;
        if !(v.is_object() || v.is_array())
            || hondo > MAX_HONDO
            || largo > super::MAX_SITIO
            || self.apuntados >= MAX_NODOS
            || self.letras + largo > MAX_LETRAS
        {
            return;
        }
        self.apuntados += 1;
        self.letras += largo;
        self.pila
            .push((format!("{camino}/{}", escapada(clave)), v, hondo));
    }
}

/// Las listas que hay, la que más parece de resultados delante.
pub(super) fn listas(v: &Value, palabras: &[String]) -> Vec<Lugar> {
    let mut hallados: Vec<(f32, Lugar)> = Vec::new();
    let mut por_ver = PorVer {
        pila: vec![(String::new(), v, 0)],
        ..PorVer::default()
    };
    while let Some((camino, v, hondo)) = por_ver.pila.pop() {
        match v {
            Value::Object(o) => {
                for (clave, v) in o {
                    por_ver.apuntar(&camino, clave, v, hondo + 1);
                }
            }
            Value::Array(filas) => {
                let titulo = filas.iter().find_map(titulo_de);
                if let Some(titulo) = titulo {
                    let lugar = Lugar {
                        lista: camino.clone(),
                        titulo,
                    };
                    let leidos = de_filas(filas, &lugar.titulo);
                    let con = leidos
                        .iter()
                        .filter(|d| super::lleva(&d.titulo, palabras))
                        .count();
                    if !leidos.is_empty() {
                        let n = leidos.len() as f32;
                        let da = leidos
                            .iter()
                            .filter(|d| {
                                d.ficha.is_some() || !d.bajadas.is_empty() || d.huella.is_some()
                            })
                            .count();
                        let puntos =
                            n.min(30.0).sqrt() * (0.1 + con as f32 / n) * (0.2 + da as f32 / n);
                        // Lo que lleva dentro la primera fila de otra lista: sus autores, sus relacionados.
                        let de_dentro = camino.contains("/0/");
                        let puntos = if de_dentro { puntos * 0.3 } else { puntos };
                        hallados.push((puntos, lugar));
                    }
                }
                // Lo que lleve dentro la primera fila puede ser otra lista, pero no la de resultados.
                if let Some(primera) = filas.first().filter(|_| hondo < 3) {
                    por_ver.apuntar(&camino, "0", primera, hondo + 1);
                }
            }
            _ => {}
        }
    }
    hallados.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.lista.len().cmp(&b.1.lista.len()))
    });
    hallados.into_iter().map(|(_, l)| l).take(8).collect()
}

fn escapada(clave: &str) -> String {
    clave.replace('~', "~0").replace('/', "~1")
}

/// Dónde lleva el título: en el objeto o, si los envuelve en otro («attributes», «metadata»), en ese.
fn titulo_de(fila: &Value) -> Option<String> {
    titulo_en(fila, 0)
}

fn titulo_en(v: &Value, hondo: usize) -> Option<String> {
    let o = v.as_object()?;
    for nombre in TITULOS {
        let Some((clave, v)) = o.iter().find(|(k, _)| k.eq_ignore_ascii_case(nombre)) else {
            continue;
        };
        if let Some(dentro) = texto_en(v, 0) {
            return Some(format!("/{}{dentro}", escapada(clave)));
        }
    }
    // El suyo propio: «scientificName», «displayTitle». El de un archivo o el de quien lo sube no son el suyo.
    let acaba = |clave: &str| {
        let clave = clave.to_ascii_lowercase();
        // En Solr, detrás va de qué clase es: «label_s», «title_t».
        let clave = ["_s", "_t", "_ss", "_txt"]
            .iter()
            .find_map(|f| clave.strip_suffix(f))
            .unwrap_or(&clave);
        ["title", "name", "titulo", "nombre", "label"]
            .iter()
            .any(|t| clave.ends_with(t))
            && ![
                "file",
                "user",
                "host",
                "path",
                "first",
                "last",
                "sub",
                "journal",
                "publisher",
            ]
            .iter()
            .any(|t| clave.contains(t))
    };
    let suyo = o
        .iter()
        .find(|(k, v)| acaba(k) && v.as_str().is_some_and(|t| !t.trim().is_empty()));
    if let Some((clave, _)) = suyo.filter(|_| hondo == 0) {
        return Some(format!("/{}", escapada(clave)));
    }
    if hondo >= 2 {
        return None;
    }
    o.iter()
        .filter(|(_, v)| v.is_object())
        .find_map(|(clave, v)| {
            let dentro = titulo_en(v, hondo + 1)?;
            Some(format!("/{}{dentro}", escapada(clave)))
        })
}

/// El camino hasta un texto que no esté vacío: él mismo, «title.rendered», «["…"]» o «[{"title": "…"}]».
fn texto_en(v: &Value, hondo: usize) -> Option<String> {
    match v {
        Value::String(t) => (!t.trim().is_empty()).then(String::new),
        Value::Array(a) if hondo < 3 => {
            texto_en(a.first()?, hondo + 1).map(|dentro| format!("/0{dentro}"))
        }
        // De varios textos, el que se llama título o, si no, el primero: «rendered», «es»…
        Value::Object(o) if hondo < 3 => {
            let se_llama = |(k, v): &(&String, &Value)| {
                v.is_string() && TITULOS.iter().any(|t| k.eq_ignore_ascii_case(t))
            };
            let suyo = o
                .iter()
                .find(se_llama)
                .or_else(|| o.iter().find(|(_, v)| v.is_string()));
            let (clave, v) = suyo?;
            texto_en(v, hondo + 1).map(|dentro| format!("/{}{dentro}", escapada(clave)))
        }
        _ => None,
    }
}

/// «10.5061/dryad.x», «doi:10.5061/dryad.x»: la dirección en la que está siempre.
fn de_un_doi(texto: &str) -> Option<String> {
    let texto = texto.trim();
    let pelado = [
        "doi:",
        "https://doi.org/",
        "http://doi.org/",
        "https://dx.doi.org/",
        "http://dx.doi.org/",
    ]
    .iter()
    .find_map(|p| {
        let (antes, resto) = texto.split_at_checked(p.len())?;
        antes.eq_ignore_ascii_case(p).then(|| resto.trim())
    })
    .unwrap_or(texto);
    let (registro, resto) = pelado.strip_prefix("10.")?.split_once('/')?;
    let vale = registro.len() >= 4
        && registro.chars().all(|c| c.is_ascii_digit() || c == '.')
        && !resto.is_empty()
        && !resto.contains(char::is_whitespace);
    vale.then(|| format!("https://doi.org/{pelado}"))
}

fn de_un_handle(texto: &str) -> Option<String> {
    let (quien, cual) = texto.split_once('/')?;
    let vale = |t: &str| {
        !t.is_empty()
            && t.chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
    };
    (quien.starts_with(|c: char| c.is_ascii_digit()) && vale(quien) && vale(cual))
        .then(|| format!("/handle/{texto}"))
}

/// Los resultados que hay en ese sitio.
pub(super) fn leer(v: &Value, lugar: &Lugar) -> Vec<Dato> {
    let filas = v.pointer(&lugar.lista).and_then(Value::as_array);
    filas.map_or_else(Vec::new, |filas| de_filas(filas, &lugar.titulo))
}

fn de_filas(filas: &[Value], titulo: &str) -> Vec<Dato> {
    filas
        .iter()
        .take(MAX_FILAS)
        .filter_map(|f| dato(f, titulo))
        .collect()
}

fn dato(fila: &Value, donde_titulo: &str) -> Option<Dato> {
    let titulo = super::pagina::limpio(fila.pointer(donde_titulo)?.as_str()?);
    if titulo.chars().filter(|c| c.is_alphanumeric()).count() < 2 {
        return None;
    }
    // Lo demás va al lado del título, o en quien lo envuelve.
    let mut suyos = vec![fila.as_object()?];
    let en_quien = donde_titulo.rsplit_once('/').map_or("", |(antes, _)| antes);
    suyos.extend(
        fila.pointer(en_quien)
            .and_then(Value::as_object)
            .filter(|_| !en_quien.is_empty()),
    );
    suyos.extend(
        fila.as_object()?
            .values()
            .filter_map(Value::as_object)
            .filter(|o| titulo_en(&Value::Object((*o).clone()), 1).is_some()),
    );
    let busca = |nombres: &[&str]| -> Vec<&Value> {
        nombres
            .iter()
            .filter_map(|n| {
                let mut todos = suyos.iter().flat_map(|o| o.iter());
                todos.find(|(k, _)| k.eq_ignore_ascii_case(n))
            })
            .map(|(_, v)| v)
            .collect()
    };
    let texto = |v: &Value| -> Option<String> {
        // «{"url": …}» y «["…"]» también se ven.
        let v = v
            .as_object()
            .and_then(|o| o.get("url").or_else(|| o.get("href")))
            .unwrap_or(v);
        let v = v.as_array().and_then(|a| a.first()).unwrap_or(v);
        v.as_str()
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
    };
    let numero = |nombres: &[&str]| {
        busca(nombres)
            .into_iter()
            .find_map(crate::adaptadores::comunes::json_u64)
    };
    let parece_enlace =
        |t: &String| t.starts_with("https://") || t.starts_with('/') || t.starts_with("magnet:");
    // Muchas interfaces ponen los enlaces aparte, cada uno con su nombre.
    let aparte: Vec<(&String, &Value)> = busca(&["_links", "links"])
        .into_iter()
        .filter_map(Value::as_object)
        .flatten()
        .collect();
    let de_aparte = |vale: fn(&str) -> bool| {
        let suyos = aparte
            .iter()
            .filter(move |(k, _)| vale(&k.to_ascii_lowercase()));
        suyos.filter_map(|(_, v)| texto(v)).find(parece_enlace)
    };
    let mut bajadas: Vec<String> = busca(&BAJADAS)
        .into_iter()
        .filter_map(texto)
        .filter(parece_enlace)
        .collect();
    if bajadas.is_empty() {
        // Un conjunto de datos lleva dentro la lista de sus archivos.
        let suyos = busca(&[
            "resources",
            "files",
            "distribution",
            "distributions",
            "attachments",
        ])
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .take(40);
        bajadas.extend(
            suyos
                .filter_map(Value::as_object)
                .filter_map(|o| {
                    ["download_url", "downloadUrl", "contentUrl", "url", "latest"]
                        .iter()
                        .find_map(|k| texto(o.get(*k)?))
                })
                .filter(|u| super::que_es(u).is_some()),
        );
    }
    if bajadas.is_empty() {
        bajadas.extend(de_aparte(|k| {
            k.ends_with("download") || k.ends_with("content")
        }));
    }
    if bajadas.is_empty() {
        // En un banco de imágenes, su dirección es la propia imagen.
        let suya = busca(&["url"]).into_iter().filter_map(texto);
        bajadas.extend(suya.filter(parece_enlace).find(|u| super::es_imagen(u)));
    }
    Some(Dato {
        titulo: titulo.chars().take(300).collect(),
        ficha: busca(&FICHAS)
            .into_iter()
            .filter_map(texto)
            .filter(parece_enlace)
            .find(|u| !super::es_imagen(u))
            .or_else(|| {
                de_aparte(|k| {
                    ["html", "self_html", "alternate", "landing", "landing_page"].contains(&k)
                })
            })
            // Su página de siempre, que también lleva a los trabajos de otros sitios.
            .or_else(|| {
                busca(&DOIS)
                    .into_iter()
                    .filter_map(texto)
                    .find_map(|t| de_un_doi(&t))
            })
            // En un repositorio, su número: «11441/1234».
            .or_else(|| {
                busca(&["handle"])
                    .into_iter()
                    .filter_map(texto)
                    .find_map(|h| de_un_handle(&h))
            })
            .or_else(|| de_aparte(|k| k == "self")),
        bajadas,
        huella: busca(&HUELLAS).into_iter().find_map(texto),
        tamano: numero(&TAMANOS).or_else(|| {
            busca(&TAMANOS)
                .into_iter()
                .filter_map(texto)
                .find_map(|t| crate::adaptadores::comunes::tamaño(&t))
        }),
        fecha: busca(&FECHAS)
            .into_iter()
            .find_map(|v| texto(v).or_else(|| v.as_i64().map(|n| n.to_string()))),
        semillas: numero(&SEMILLAS),
        sanguijuelas: numero(&SANGUIJUELAS),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un nombre larguísimo con muchas cosas dentro no se copia una vez por cada una.
    #[test]
    fn lo_que_se_apunta_tiene_tope() {
        let (vacio, numero) = (serde_json::json!([]), serde_json::json!(1));
        let mut p = PorVer::default();
        p.apuntar("", &"x".repeat(3_000), &vacio, 1);
        p.apuntar("", "numero", &numero, 1);
        p.apuntar("", "hondo", &vacio, MAX_HONDO + 1);
        assert!(p.pila.is_empty());
        let camino = format!("/{}", "x".repeat(1_000));
        for n in 0..10_000 {
            p.apuntar(&camino, &n.to_string(), &vacio, 1);
        }
        let letras: usize = p.pila.iter().map(|(c, ..)| c.len()).sum();
        assert!(letras <= MAX_LETRAS && p.pila.len() < 10_000, "{letras}");
        let mut p = PorVer::default();
        for _ in 0..=MAX_NODOS {
            p.apuntar("", "a", &vacio, 1);
        }
        assert_eq!(p.pila.len(), MAX_NODOS);
        // Con la lista de verdad al lado, se encuentra.
        let mut v = serde_json::json!({"docs": [{"title": "Faros", "url": "/1"}]});
        v["x".repeat(3_000)] = serde_json::json!({"a": {}, "b": []});
        let hay = listas(&v, &crate::rank::palabras_clave("faros"));
        assert_eq!(hay[0].lista, "/docs");
    }

    #[test]
    fn de_un_conjunto_de_datos_se_bajan_sus_archivos() {
        let v: Value = serde_json::from_str(
            r#"{"result":{"results":[{"title":"Faros de la costa","url":"https://a.org/d/faros","resources":[
                {"name":"Web","url":"https://a.org/visor"},{"name":"CSV","url":"https://a.org/faros.zip"}]}]}}"#,
        )
        .expect("vale");
        let lugar = &listas(&v, &crate::rank::palabras_clave("faros"))[0];
        assert_eq!(lugar.lista, "/result/results");
        assert_eq!(leer(&v, lugar)[0].bajadas, ["https://a.org/faros.zip"]);
    }

    #[test]
    fn en_un_banco_de_imagenes_se_baja_la_imagen_y_se_abre_su_pagina() {
        let v: Value = serde_json::from_str(
            r#"{"results":[{"title":"Faro","url":"https://a.org/f/1_b.jpg","foreign_landing_url":"https://a.org/f/1"}],
                "docs":[{"label_s":"Los faros","uri_s":"https://a.org/h/1"},{"label_s":"Más faros","uri_s":"https://a.org/h/2"}]}"#,
        )
        .expect("vale");
        let lee = |lista: &str, titulo: &str| {
            leer(
                &v,
                &Lugar {
                    lista: lista.into(),
                    titulo: titulo.into(),
                },
            )
            .remove(0)
        };
        let d = lee("/results", "/title");
        assert_eq!(
            (&*d.bajadas[0], d.ficha.as_deref()),
            ("https://a.org/f/1_b.jpg", Some("https://a.org/f/1"))
        );
        assert_eq!(titulo_de(&v["docs"][0]).as_deref(), Some("/label_s"));
        assert_eq!(
            lee("/docs", "/label_s").ficha.as_deref(),
            Some("https://a.org/h/1")
        );
    }

    #[test]
    fn lo_relacionado_con_el_primero_no_es_la_lista() {
        let v: Value = serde_json::from_str(
            r#"{"hits":[{"title":"Dos fotones","url":"/1","relations":[{"title":"Faros de ejemplo","url":"/9"}]},
                {"title":"Los faros","url":"/2"},{"title":"Mareas","url":"/3"},{"title":"Costas","url":"/4"}]}"#,
        )
        .expect("vale");
        let hay = listas(&v, &crate::rank::palabras_clave("faros"));
        assert_eq!(hay[0].lista, "/hits");
    }

    #[test]
    fn de_un_repositorio_la_ficha_sale_de_su_numero() {
        let v: Value = serde_json::from_str(
            r#"{"_embedded":{"searchResult":{"_embedded":{"objects":[{"type":"discover","_embedded":{"indexableObject":{
                "uuid":"1","name":"Faros de Cádiz","handle":"11441/77"}}}]}}}}"#,
        )
        .expect("vale");
        let lugar = &listas(&v, &crate::rank::palabras_clave("faros"))[0];
        assert_eq!(
            leer(&v, lugar)[0].ficha.as_deref(),
            Some("/handle/11441/77")
        );
        assert_eq!(de_un_handle("https://a.org/x"), None);
    }

    #[test]
    fn se_encuentra_la_lista_en_formas_distintas() {
        let palabras = crate::rank::palabras_clave("faros");
        for (json, lista, titulo, n) in [
            (
                r#"{"menu":[{"name":"Inicio"},{"name":"Todo"},{"name":"Ayuda"}],"response":{"docs":[{"title":"Faros","url":"https://a.org/1"},{"title":"Más faros","url":"/2"}]}}"#,
                "/response/docs",
                "/title",
                2,
            ),
            (
                r#"[{"id":1,"title":{"rendered":"Los faros &amp; el mar"},"link":"https://a.org/1"}]"#,
                "",
                "/title/rendered",
                1,
            ),
            (
                r#"{"message":{"items":[{"title":["Los faros"],"URL":"https://a.org/1"}]}}"#,
                "/message/items",
                "/title/0",
                1,
            ),
            (
                r#"{"data":[{"id":"x","attributes":{"titles":[{"lang":"es","title":"Los faros"}],"url":"https://a.org/1"}}]}"#,
                "/data",
                "/attributes/titles/0/title",
                1,
            ),
            (
                r#"{"a/b":{"items":[{"Nombre":"Faros","magnet":"magnet:?xt=urn:btih:x","size":"1.5 GB","seeders":"7"}]}}"#,
                "/a~1b/items",
                "/Nombre",
                1,
            ),
        ] {
            let v: Value = serde_json::from_str(json).expect("json");
            let lugar = &listas(&v, &palabras)[0];
            assert_eq!((&*lugar.lista, &*lugar.titulo), (lista, titulo));
            assert_eq!(leer(&v, lugar).len(), n);
        }
        let v = serde_json::json!([{"title": "Faros", "url": {"url": "https://a.org/1"}, "size": "1.5 GB", "seeders": "7", "download": ["https://a.org/x.zip"], "date": 1_700_000_000}]);
        let d = leer(&v, &listas(&v, &palabras)[0]).remove(0);
        assert_eq!(d.ficha.as_deref(), Some("https://a.org/1"));
        assert_eq!(d.bajadas, ["https://a.org/x.zip"]);
        assert_eq!(
            (d.semillas, d.fecha.as_deref()),
            (Some(7), Some("1700000000"))
        );
        assert!(d.tamano.is_some_and(|t| t > 1_400_000_000));
        assert!(listas(&serde_json::json!({"error": "no"}), &palabras).is_empty());
    }
}
