use serde_json::Value;

use crate::category::Category;
use crate::hit::{SearchHit, parse_quality};
use crate::idioma::{Idioma, detectar};
use crate::juego::{Juego, Permiso};
use crate::magnet::encode_component;
use crate::net::client::es_url_http;
use crate::source::SourceKind;
use crate::temas::Pedido;

use super::comunes::{fecha, json_u64};
use super::lenguas;
use super::licencias::abierta;

/// ¿Lo que dice de sí un programa de Internet Archive es que es un juego?
fn es_juego(colecciones: &Value, materias: &Value) -> bool {
    let textos = |v: &Value| -> Vec<String> {
        match v {
            Value::Array(varios) => varios
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<&str>>(),
            uno => uno.as_str().into_iter().collect(),
        }
        .iter()
        .map(|t| t.to_ascii_lowercase())
        .collect()
    };
    textos(colecciones).iter().any(|c| c.contains("games"))
        || textos(materias).iter().any(|m| {
            [
                "game",
                "games",
                "video game",
                "juego",
                "juegos",
                "fps",
                "first person shooters",
            ]
            .contains(&m.as_str())
        })
}

/// Construye la ruta de búsqueda de Internet Archive.
pub(crate) fn ruta_busqueda(texto: &str, categoria: Option<Category>) -> String {
    let filtro = match categoria {
        Some(Category::Music) => "(collection:etree OR mediatype:audio)",
        Some(Category::Movies) => "mediatype:movies",
        Some(Category::Libros) => "mediatype:texts",
        Some(Category::Programas | Category::Games | Category::Otros) => "mediatype:software",
        _ => {
            "(mediatype:movies OR mediatype:audio OR collection:etree OR mediatype:software OR mediatype:texts)"
        }
    };
    let palabras = consulta_de_archive(texto);
    let lucene = if palabras.is_empty() {
        filtro.to_owned()
    } else {
        format!("({palabras}) AND {filtro}")
    };
    ruta(&lucene)
}

/// Con la pregunta escrita como la entiende.
fn ruta(lucene: &str) -> String {
    let q_ia = encode_component(lucene);
    format!(
        "/advancedsearch.php?q={q_ia}&fl%5B%5D=identifier&fl%5B%5D=title&fl%5B%5D=creator&fl%5B%5D=mediatype&fl%5B%5D=collection&fl%5B%5D=subject&fl%5B%5D=language&fl%5B%5D=downloads&fl%5B%5D=item_size&fl%5B%5D=publicdate&fl%5B%5D=licenseurl&fl%5B%5D=rights&fl%5B%5D=access-restricted-item&fl%5B%5D=runtime&fl%5B%5D=year&fl%5B%5D=imagecount&rows=50&output=json"
    )
}

/// Los juegos: lo mismo que [`parse`], con su permiso. Lo que no lo tiene explícito se queda sin
/// descarga y solo se abre su página, que es donde está lo que se sepa de él.
///
/// Vale para todo lo que contesta esa búsqueda y no solo para lo que se clasifica como juego: lo demás
/// también se puede llegar a ver, detrás.
pub(crate) fn parse_juegos(cuerpo: &str) -> Result<Vec<(SearchHit, Juego)>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("internet-archive: {e}"))?;
    let docs = v["response"]["docs"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let de: std::collections::HashMap<String, &Value> = docs
        .iter()
        .filter_map(|d| {
            let id = d["identifier"].as_str()?.trim();
            Some((
                format!("https://archive.org/details/{}", encode_component(id)),
                d,
            ))
        })
        .collect();
    Ok(parse(cuerpo)?
        .into_iter()
        .map(|mut hit| {
            let doc = hit.source_url.as_ref().and_then(|u| de.get(u));
            let licencia = doc.and_then(|d| permiso_explicito(&d["licenseurl"]));
            let restringido = doc.is_some_and(|d| {
                texto_o_lista(&d["rights"])
                    .as_deref()
                    .is_some_and(es_restringido)
                    || texto_o_lista(&d["licenseurl"])
                        .as_deref()
                        .is_some_and(es_restringido)
            });
            if licencia.is_none() || restringido {
                hit.torrent_url = None;
            }
            let id = hit.source_url.as_deref().and_then(|u| u.rsplit('/').next());
            let juego = Juego {
                caratula: id.map(|id| format!("https://archive.org/services/img/{id}")),
                idioma: match hit.idioma {
                    Idioma::Castellano => Some("Español".to_owned()),
                    Idioma::Ingles => Some("Inglés".to_owned()),
                    _ => None,
                },
                permiso: if restringido {
                    Permiso::SinComprobar
                } else {
                    licencia.map_or(Permiso::SinComprobar, |l| {
                        Permiso::Dado(format!("{l}, según quien lo subió"))
                    })
                },
                ..Juego::default()
            };
            (hit, juego)
        })
        .collect())
}

fn texto_o_lista(v: &Value) -> Option<String> {
    match v {
        Value::Array(valores) => {
            let unidos = valores
                .iter()
                .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
                .collect::<Vec<_>>()
                .join("; ");
            (!unidos.is_empty()).then_some(unidos)
        }
        otro => otro
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    }
}

fn es_restringido(texto: &str) -> bool {
    let texto = texto.to_ascii_lowercase();
    [
        "loan-only",
        "loan",
        "only on loan",
        "on loan",
        "borrow-only",
        "borrow",
        "restricted",
        "access-restricted",
        "access restricted",
        "solo en préstamo",
        "solo en prestamo",
        "préstamo únicamente",
        "prestamo unicamente",
        "acceso restringido",
        "no se permite descargar",
    ]
    .iter()
    .any(|marca| texto.contains(marca))
}

/// La licencia por su nombre, «CC BY-NC 3.0», y no por la dirección de sus condiciones. La que no se conoce, como venga.
fn con_nombre(licencia: &str) -> String {
    let Some(nombre) = abierta(licencia) else {
        return licencia.to_owned();
    };
    let version = licencia
        .to_ascii_lowercase()
        .split_once("creativecommons.org/licenses/")
        .and_then(|(_, ruta)| ruta.split('/').nth(1).map(str::to_owned))
        .filter(|v| v.len() == 3 && v.parse::<f32>().is_ok());
    match version {
        Some(version) => format!("{nombre} {version}"),
        None => nombre,
    }
}

/// Los libros que solo se leen allí, con cuenta y por turnos: sus archivos no se dejan bajar.
fn solo_se_presta(doc: &Value) -> bool {
    let cerrado = &doc["access-restricted-item"];
    let de_prestamo = |c: &str| ["inlibrary", "printdisabled"].contains(&c);
    let en = &doc["collection"];
    cerrado.as_str() == Some("true")
        || cerrado == true
        || en.as_str().is_some_and(de_prestamo)
        || en
            .as_array()
            .is_some_and(|c| c.iter().filter_map(Value::as_str).any(de_prestamo))
}

/// Conserva la licencia y los derechos que la ficha de Archive.org muestra y detecta préstamos.
pub(crate) fn licencia_y_restriccion(doc: &Value) -> (Option<String>, bool) {
    let licencia = texto_o_lista(&doc["licenseurl"]);
    let derechos = texto_o_lista(&doc["rights"]);
    let restringido = derechos.as_deref().is_some_and(es_restringido)
        || licencia.as_deref().is_some_and(es_restringido)
        || solo_se_presta(doc);
    let visible = match (licencia, derechos) {
        (Some(l), Some(r)) => Some(format!("{}. Derechos: {r}", con_nombre(&l))),
        (Some(l), None) => Some(con_nombre(&l)),
        (None, Some(r)) => Some(format!("Derechos: {r}")),
        (None, None) => None,
    };
    (visible, restringido)
}

/// Las condiciones de su licencia, si es una sola. La dirección la escribe quien lo sube: solo se enlaza la
/// de quien publica licencias.
fn url_de_licencia(licencias: &Value) -> Option<String> {
    const CASAS: [&str; 4] = [
        "creativecommons.org",
        "gnu.org",
        "opensource.org",
        "opendatacommons.org",
    ];
    let una = match licencias {
        Value::Array(varias) => match varias.as_slice() {
            [una] => una,
            _ => return None,
        },
        una => una,
    };
    let mut url = reqwest::Url::parse(una.as_str()?.trim()).ok()?;
    let casa = url.host_str()?;
    if !CASAS.contains(&casa.strip_prefix("www.").unwrap_or(casa))
        || !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.set_scheme("https").ok()?;
    Some(url.into())
}

/// Lo demás que hay allí con el mismo autor.
fn url_del_autor(autor: &str) -> String {
    let autor = autor.replace('\\', "\\\\").replace('"', "\\\"");
    let consulta = encode_component(&format!("creator:\"{autor}\""));
    format!("https://archive.org/search?query={consulta}")
}

/// La licencia, si es una que se conoce y deja repartirlo. Lo escrito a mano en `rights` no vale: puede
/// decir cualquier cosa, también lo contrario.
fn permiso_explicito(licencias: &Value) -> Option<String> {
    let una = |v: &Value| v.as_str().and_then(abierta_o_libre);
    match licencias {
        // Con varias, todas tienen que dejarlo.
        Value::Array(varias) => {
            let leidas: Option<Vec<String>> = varias.iter().map(una).collect();
            leidas.filter(|l| !l.is_empty()).map(|l| l.join(" y "))
        }
        otra => una(otra),
    }
}

/// Las de [`abierta`] y, por ser programas, las de la GNU.
fn abierta_o_libre(licencia: &str) -> Option<String> {
    abierta(licencia).or_else(|| {
        let l = licencia.trim().to_ascii_lowercase();
        let resto = l
            .strip_prefix("https://")
            .or_else(|| l.strip_prefix("http://"))?;
        let nombre = resto
            .strip_prefix("www.")
            .unwrap_or(resto)
            .strip_prefix("gnu.org/")?;
        ["agpl", "lgpl", "gpl"]
            .into_iter()
            .find(|g| {
                nombre
                    .rsplit('/')
                    .find(|t| !t.is_empty())
                    .is_some_and(|t| t.starts_with(g))
            })
            .map(str::to_uppercase)
    })
}

/// Para Internet Archive: cada palabra tiene que estar en el título, el autor o la materia. En la
/// descripción no vale: ahí cualquier pódcast cita la música que lleva.
pub(crate) fn consulta_de_archive(texto: &str) -> String {
    let palabras = consulta_lucene(texto);
    if palabras.is_empty() {
        return palabras;
    }
    palabras
        .split(" AND ")
        .map(|p| format!("(title:{p} OR creator:{p} OR subject:{p})"))
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// Lo que se le pregunta por un tema, por tandas: a la siguiente solo se llega si la anterior no da nada. En cada una va delante
/// lo que lo dice todo («cocina mexicana») y detrás lo del tema entero.
///
/// `lo_suyo` es de qué parte de Internet Archive tiene que ser.
pub(crate) fn por_tema(
    pedido: &Pedido,
    lo_suyo: &str,
    ruta: impl Fn(&str) -> String,
) -> Vec<Vec<String>> {
    let enteras: Vec<String> = pedido
        .enteras
        .iter()
        .map(|frase| consulta_de_archive(frase))
        .filter(|q| !q.is_empty())
        .map(|q| format!("({q})"))
        .collect();
    let del_tema = pedido.tema.map(|t| {
        let materias: Vec<String> = t.materias.iter().map(|m| format!("\"{m}\"")).collect();
        format!("subject:({})", materias.join(" OR "))
    });
    let preguntas: Vec<String> = (!enteras.is_empty())
        .then(|| enteras.join(" OR "))
        .into_iter()
        .chain(del_tema)
        .collect();
    let en_su_idioma = lenguas::en_archive().map(|l| format!(" AND {l}"));
    en_su_idioma
        .into_iter()
        .chain([String::new()])
        .map(|idioma| {
            preguntas
                .iter()
                .map(|q| ruta(&format!("({q}) AND {lo_suyo}{idioma}")))
                .collect()
        })
        .collect()
}

/// Los libros, las películas y la música de un tema. Aquí nadie ha dicho qué título quiere, así que solo se propone lo que se
/// puede dar: lo que tiene ya sus años y lo que lleva su licencia. Lo demás, con las palabras de siempre.
pub(crate) fn rutas_de_tema(
    pedido: &Pedido,
    categoria: Option<Category>,
) -> Option<Vec<Vec<String>>> {
    /// Lo publicado hasta entonces es de dominio público donde está Internet Archive.
    const CON_SUS_ANOS: &str = "date:[0001-01-01 TO 1930-12-31]";
    let lo_suyo = match categoria? {
        Category::Libros => {
            format!("mediatype:texts AND {CON_SUS_ANOS} AND NOT access-restricted-item:true")
        }
        Category::Movies => {
            // La licencia de una película reciente la pone quien la sube, y casi nunca es suya.
            format!(
                "collection:feature_films AND (licenseurl:* OR {CON_SUS_ANOS}) AND NOT date:[1971-01-01 TO 2100-01-01]"
            )
        }
        Category::Music => {
            "mediatype:audio AND collection:(netlabels OR etree OR musopen)".to_owned()
        }
        _ => return None,
    };
    let mut tandas = por_tema(pedido, &lo_suyo, |lucene| {
        ruta(lucene) + "&sort%5B%5D=downloads+desc"
    });
    // Una canción no dice en qué idioma está.
    if categoria == Some(Category::Music) {
        tandas.drain(..tandas.len().saturating_sub(1));
    }
    Some(tandas)
}

/// Con cuarenta palabras, Internet Archive contesta un error 400.
const PALABRAS: usize = 25;

/// Las palabras que describen lo buscado, escapadas y unidas con «Y»: sin eso su buscador devuelve
/// lo que lleve cualquiera de ellas, hasta un «de».
pub(crate) fn consulta_lucene(texto: &str) -> String {
    let todas: Vec<&str> = texto
        .split_whitespace()
        .filter(|p| p.chars().any(char::is_alphanumeric))
        .collect();
    let clave: Vec<&str> = todas
        .iter()
        .filter(|p| !crate::rank::es_vacia(p))
        .copied()
        .collect();
    let usadas = if clave.is_empty() { todas } else { clave };
    usadas
        .into_iter()
        .take(PALABRAS)
        .map(escapar_lucene)
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// Internet Archive: JSON `response.docs[]` sin infohash ni seeders.
/// Cada elemento enlaza su archivo `.torrent` oficial (`_archive.torrent`).
pub(crate) fn parse(cuerpo: &str) -> Result<Vec<SearchHit>, String> {
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| format!("internet-archive: {e}"))?;
    let Some(docs) = v["response"]["docs"].as_array() else {
        return Err("internet-archive: respuesta sin response.docs".to_owned());
    };
    let mut hits = Vec::new();
    for doc in docs {
        let Some(id) = doc["identifier"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let id_enc = encode_component(id);
        let torrent_url = format!("https://archive.org/download/{id_enc}/{id_enc}_archive.torrent");
        if !es_url_http(&torrent_url) {
            continue;
        }
        let source_url = Some(format!("https://archive.org/details/{id_enc}"));
        let title = doc["title"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id)
            .to_owned();
        let mediatype = doc["mediatype"].as_str().unwrap_or("").to_ascii_lowercase();
        let es_etree = en_coleccion(&doc["collection"], "etree") || mediatype == "etree";
        let category = if es_etree || mediatype == "audio" {
            Category::Music
        } else if mediatype == "movies" {
            Category::Movies
        } else if mediatype == "texts" {
            Category::Libros
        } else if mediatype == "software" {
            if es_juego(&doc["collection"], &doc["subject"]) {
                Category::Games
            } else {
                Category::Programas
            }
        } else {
            Category::Otros
        };
        let idioma = idioma_desde_doc(&doc["language"], &title);
        let category_code = (!mediatype.is_empty()).then_some(mediatype);
        let quality = Some(parse_quality(&title));
        let (licencia_visible, restringido) = licencia_y_restriccion(doc);
        let autor = autor(&doc["creator"]);
        // Los sellos ponen su portada. De lo demás, la que da suele ser la onda del sonido.
        let con_portada =
            category == Category::Music && en_coleccion(&doc["collection"], "netlabels");
        hits.push(SearchHit {
            title,
            source: SourceKind::InternetArchive,
            category,
            category_code,
            infohash: None,
            magnet: None,
            torrent_url: (!restringido).then_some(torrent_url),
            descarga_directa: None,
            idioma,
            trackers: vec![],
            size: json_u64(&doc["item_size"]),
            seeders: None,
            leechers: None,
            file_count: None,
            grabs: json_u64(&doc["downloads"]),
            added: doc["publicdate"].as_str().and_then(fecha),
            imdb_id: None,
            sha256s: vec![],
            quality,
            source_url,
            private: false,
            trusted: None,
            tambien_en: vec![],
            video: None,
            procedencia: crate::procedencia::Procedencia {
                autor_url: autor.as_deref().map(url_del_autor),
                autor,
                licencia: licencia_visible,
                licencia_url: url_de_licencia(&doc["licenseurl"]),
                miniatura: con_portada
                    .then(|| format!("https://archive.org/services/img/{id_enc}")),
                // «documentary», «Documentales», también dentro de una lista.
                documental: doc["subject"]
                    .to_string()
                    .to_ascii_lowercase()
                    .contains("documenta"),
                segundos: segundos(&doc["runtime"]),
                paginas: json_u64(&doc["imagecount"]).and_then(|n| u32::try_from(n).ok()),
                ano: json_u64(&doc["year"]).and_then(|n| u16::try_from(n).ok()),
                ..Default::default()
            },
        });
    }
    Ok(hits)
}

/// Lo que dura, como lo escribe cada cual: «0:16:36», «17:00», «75 min.». Otra cosa no se adivina.
pub(crate) fn segundos(valor: &Value) -> Option<u32> {
    const UN_DIA_Y_MEDIO: u32 = 36 * 3_600;
    let dice = valor.as_str()?.trim().to_ascii_lowercase();
    let total = if dice.contains(':') {
        dice.split(':').try_fold(0_u32, |van, parte| {
            let n: u32 = parte.trim().split('.').next()?.parse().ok()?;
            van.checked_mul(60)?.checked_add(n)
        })?
    } else {
        let (n, unidad) = dice.split_once(' ')?;
        let minutos: u32 = n.parse().ok().filter(|_| unidad.starts_with("min"))?;
        minutos.checked_mul(60)?
    };
    (1..UN_DIA_Y_MEDIO).contains(&total).then_some(total)
}

/// Quién lo hizo, según su ficha: un nombre o varios. Lo escribe quien lo sube.
pub(crate) fn autor(valor: &Value) -> Option<String> {
    let nombre = match valor {
        Value::Array(varios) => varios.first()?.as_str()?,
        uno => uno.as_str()?,
    };
    let nombre: String = nombre
        .chars()
        .filter(|c| !c.is_control() && !crate::texto::cambia_el_sentido(*c))
        .collect();
    let nombre = nombre.trim();
    (!nombre.is_empty() && nombre.len() < 120).then(|| nombre.to_owned())
}

/// Escapa operadores y caracteres especiales de la sintaxis Lucene para que una búsqueda
/// literal (p. ej. `alien: covenant (2017)`) no rompa la consulta.
pub(crate) fn escapar_lucene(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len() + 8);
    for ch in texto.trim().chars() {
        match ch {
            '+' | '-' | '&' | '|' | '!' | '(' | ')' | '{' | '}' | '[' | ']' | '^' | '"' | '~'
            | '*' | '?' | ':' | '\\' | '/' => {
                out.push('\\');
                out.push(ch);
            }
            otro => out.push(otro),
        }
    }
    // Evita que palabras reservadas AND/OR/NOT actúen como operadores booleanos.
    out.split_whitespace()
        .map(|tok| match tok {
            "AND" | "OR" | "NOT" => tok.to_ascii_lowercase(),
            _ => tok.to_owned(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn en_coleccion(valor: &Value, cual: &str) -> bool {
    match valor {
        Value::String(s) => s.eq_ignore_ascii_case(cual),
        Value::Array(arr) => arr
            .iter()
            .filter_map(Value::as_str)
            .any(|s| s.eq_ignore_ascii_case(cual)),
        _ => false,
    }
}

fn idioma_desde_doc(valor: &Value, titulo: &str) -> Idioma {
    let del_titulo = detectar(titulo);
    if del_titulo != Idioma::NoDice {
        return del_titulo;
    }
    let contiene = |codigo: &str| match valor {
        Value::String(s) => s.eq_ignore_ascii_case(codigo),
        Value::Array(arr) => arr
            .iter()
            .filter_map(Value::as_str)
            .any(|s| s.eq_ignore_ascii_case(codigo)),
        _ => false,
    };
    if contiene("spa") || contiene("spanish") || contiene("es") {
        Idioma::Castellano
    } else if contiene("eng") || contiene("english") || contiene("en") {
        Idioma::Ingles
    } else if valor.is_null() {
        Idioma::NoDice
    } else {
        Idioma::Otro
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_dura_se_lee_como_lo_escriba_cada_cual() {
        for (dice, son) in [
            ("0:16:36", Some(996)),
            ("17:00", Some(1_020)),
            ("75 min.", Some(4_500)),
            ("27 Min", Some(1_620)),
            ("13:29:27", Some(48_567)),
            ("un rato", None),
            ("0", None),
            ("99:99:99:99", None),
        ] {
            assert_eq!(segundos(&Value::from(dice)), son, "{dice}");
        }
        assert_eq!(segundos(&Value::Null), None);
    }

    #[test]
    fn un_programa_que_dice_ser_un_juego_entra_en_juegos() {
        let cuerpo = r#"{"response":{"docs":[
          {"identifier":"a","title":"freedoom","mediatype":"software","subject":["first person shooters","doom"]},
          {"identifier":"b","title":"motor","mediatype":"software","subject":"game engine"},
          {"identifier":"c","title":"clásico","mediatype":"software","collection":["softwarelibrary_msdos_games"]}
        ]}}"#;
        let categorias: Vec<Category> = parse(cuerpo)
            .expect("se entiende")
            .iter()
            .map(|h| h.category)
            .collect();
        assert_eq!(
            categorias,
            [Category::Games, Category::Programas, Category::Games]
        );
        assert!(ruta_busqueda("freedoom", Some(Category::Games)).contains("software"));
    }

    /// «La ladrona de libros» consta con sus archivos y su tamaño, pero solo se lee allí.
    #[test]
    fn un_libro_que_solo_se_presta_no_se_puede_bajar() {
        let cuerpo = r#"{"response":{"docs":[
          {"identifier":"a","title":"a","mediatype":"texts","access-restricted-item":"true"},
          {"identifier":"b","title":"b","mediatype":"texts","collection":["internetarchivebooks","inlibrary"]},
          {"identifier":"c","title":"c","mediatype":"texts","collection":"printdisabled"},
          {"identifier":"d","title":"d","mediatype":"texts","collection":["opensource"]}
        ]}}"#;
        let hits = parse(cuerpo).expect("se entiende");
        let se_bajan: Vec<bool> = hits.iter().map(|h| h.torrent_url.is_some()).collect();
        assert_eq!(se_bajan, [false, false, false, true]);
        assert!(ruta_busqueda("x", None).contains("access-restricted-item"));
    }

    #[test]
    fn muestra_licencia_y_bloquea_el_prestamo_restringido() {
        let body = r#"{"response":{"docs":[
          {"identifier":"loan","title":"Libro prestado","mediatype":"texts","rights":"Available for borrowing only","licenseurl":"https://creativecommons.org/publicdomain/zero/1.0/"},
          {"identifier":"open","title":"Libro abierto","mediatype":"texts","rights":"Public domain"}
        ]}}"#;
        let hits = parse(body).expect("JSON de Archive");
        assert_eq!(hits.len(), 2);
        assert!(hits[0].torrent_url.is_none());
        assert!(
            hits[0]
                .procedencia
                .licencia
                .as_deref()
                .is_some_and(|s| s.contains("Available for borrowing only"))
        );
        assert!(
            hits[1]
                .procedencia
                .licencia
                .as_deref()
                .is_some_and(|s| s.contains("Public domain"))
        );
    }

    #[test]
    fn lee_la_respuesta_guardada_con_licencia_y_derechos() {
        let ruta = ruta_busqueda("juegos libres", None);
        assert!(ruta.contains("licenseurl") && ruta.contains("rights"));
        let hits = parse(include_str!(
            "../../tests/fixtures/internet-archive-rights.json"
        ))
        .expect("respuesta de búsqueda guardada");
        assert!(!hits.is_empty());
        assert!(hits.iter().any(|hit| {
            hit.procedencia.licencia.as_deref().is_some_and(|licencia| {
                licencia.starts_with("CC ") || licencia == "dominio público"
            })
        }));
        assert_eq!(
            con_nombre("http://creativecommons.org/licenses/by-nc-nd/3.0/"),
            "CC BY-NC-ND 3.0"
        );
    }

    #[test]
    fn un_disco_de_un_sello_trae_portada_licencia_y_autor() {
        let hit = parse(include_str!(
            "../../tests/fixtures/internet_archive_netlabels.json"
        ))
        .expect("respuesta guardada")
        .remove(0);
        assert_eq!(hit.category, Category::Music);
        assert!(hit.torrent_url.is_some());
        let p = hit.procedencia;
        assert_eq!(p.autor.as_deref(), Some("de dormitor"));
        assert_eq!(
            p.autor_url.as_deref(),
            Some("https://archive.org/search?query=creator%3A%22de%20dormitor%22")
        );
        assert_eq!(p.licencia.as_deref(), Some("CC BY-ND 3.0"));
        assert_eq!(
            p.licencia_url.as_deref(),
            Some("https://creativecommons.org/licenses/by-nd/3.0/")
        );
        let portada = p.miniatura.expect("con portada");
        assert_eq!(
            portada,
            "https://archive.org/services/img/DDN-001_de_dormitor_001"
        );
        assert!(crate::caratulas::admitida(&portada));
    }

    #[test]
    fn la_musica_sin_licencia_se_baja_igual_y_se_dice() {
        use crate::procedencia::{SIN_LICENCIA, uso};
        let hits = parse(
            r#"{"response":{"docs":[
              {"identifier":"concierto","title":"Un concierto","mediatype":"etree","collection":["etree"]},
              {"identifier":"cerrado","title":"Otro","mediatype":"audio","access-restricted-item":"true"}
            ]}}"#,
        )
        .expect("respuesta de Archive");
        assert!(hits[0].torrent_url.is_some(), "como siempre");
        assert!(hits[1].torrent_url.is_none(), "ese no se deja bajar");
        let p = &hits[0].procedencia;
        assert_eq!(uso(p.licencia.as_deref()).frase(), SIN_LICENCIA);
        assert_eq!(
            (&p.miniatura, &p.licencia_url, &p.autor_url),
            (&None, &None, &None)
        );
    }

    #[test]
    fn solo_se_enlazan_las_condiciones_de_quien_publica_licencias() {
        let url = |v: Value| url_de_licencia(&v);
        for (declarada, enlace) in [
            (
                "http://creativecommons.org/licenses/by/4.0/",
                "https://creativecommons.org/licenses/by/4.0/",
            ),
            (
                "http://www.gnu.org/licenses/gpl-3.0.html",
                "https://www.gnu.org/licenses/gpl-3.0.html",
            ),
        ] {
            assert_eq!(url(declarada.into()).as_deref(), Some(enlace));
            assert_eq!(url(vec![declarada].into()).as_deref(), Some(enlace));
        }
        for mala in [
            "https://malo.example/creativecommons.org/licenses/by/4.0/",
            "https://creativecommons.org.malo.example/licenses/by/4.0/",
            "https://creativecommons.org@malo.example/licenses/by/4.0/",
            "https://alguien@creativecommons.org/licenses/by/4.0/",
            "https://creativecommons.org:8443/licenses/by/4.0/",
            "javascript:alert(1)//creativecommons.org/licenses/by/4.0/",
            "file://creativecommons.org/licenses/by/4.0/",
            "CC BY 4.0",
        ] {
            assert_eq!(url(mala.into()), None, "{mala}");
        }
        let dos = vec!["https://creativecommons.org/licenses/by/4.0/"; 2];
        assert_eq!(url(dos.into()), None, "con varias, ninguna es la suya");
    }

    #[test]
    fn el_nombre_del_autor_no_se_sale_de_su_busqueda() {
        assert_eq!(
            url_del_autor(r#"A" OR title:"b\&c#d"#),
            "https://archive.org/search?query=creator%3A%22A%5C%22%20OR%20title%3A%5C%22b%5C%5C%26c%23d%22"
        );
    }

    #[test]
    fn derechos_restringidos_tambien_anulan_un_permiso_abierto_en_juegos() {
        let body = r#"{"response":{"docs":[
          {"identifier":"game","title":"Juego prestado","mediatype":"software","subject":"game","licenseurl":"https://creativecommons.org/publicdomain/zero/1.0/","rights":"access restricted to loan"}
        ]}}"#;
        let (hit, game) = parse_juegos(body).expect("JSON de Archive").remove(0);
        assert!(hit.torrent_url.is_none());
        assert_eq!(game.permiso, Permiso::SinComprobar);
    }
}
