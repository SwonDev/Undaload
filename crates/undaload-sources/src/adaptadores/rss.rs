use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::net::client::es_url_http;

/// Item crudo de un feed RSS/Atom (campos por nombre local, sin namespaces).
#[derive(Default)]
pub(crate) struct RssItem {
    pub(crate) title: String,
    pub(crate) link: Option<String>,
    pub(crate) guid: Option<String>,
    pub(crate) description: String,
    pub(crate) enclosure_url: Option<String>,
    pub(crate) enclosure_length: Option<u64>,
    pub(crate) enclosure_type: Option<String>,
    campos: Vec<(String, String)>,
}

impl RssItem {
    /// Valor de un campo (local-name en minúsculas; el primero si hay duplicados). Vacío → None.
    pub(crate) fn campo(&self, nombre: &str) -> Option<&str> {
        let (_, v) = self.campos.iter().find(|(k, _)| k == nombre)?;
        (!v.is_empty()).then_some(v.as_str())
    }
}

/// Asigna el texto de un elemento hijo de `item` a su campo (title/link/guid/description o
/// campos sueltos por nombre local). Link y guid vacíos cuentan como ausentes.
fn asignar(item: &mut RssItem, nombre: &str, valor: String) {
    match nombre {
        "title" => item.title = valor,
        "link" => item.link = no_vacio(valor),
        "guid" => item.guid = no_vacio(valor),
        "description" | "encoded" | "content" | "summary" => item.description = valor,
        _ => item.campos.push((nombre.to_owned(), valor)),
    }
}

fn no_vacio(valor: String) -> Option<String> {
    (!valor.is_empty()).then_some(valor)
}

pub(crate) fn lower(name: &str) -> String {
    name.to_ascii_lowercase()
}

/// Atributos de un elemento (clave por local-name, valor sin escapar).
pub(crate) fn attrs(e: &BytesStart) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut it = e.attributes();
    it.with_checks(false);
    for a in it.flatten() {
        let key = lower(a.key.local_name().as_ref());
        let value = a
            .normalized_value(XmlVersion::Implicit1_0)
            .map(|v| v.into_owned())
            .unwrap_or_else(|_| a.value.into_owned());
        out.push((key, value));
    }
    out
}

pub(crate) fn attr<'a>(list: &'a [(String, String)], key: &str) -> Option<&'a str> {
    list.iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.trim())
        .filter(|v| !v.is_empty())
}

fn capturar_enclosure(item: &mut RssItem, nombre: &str, e: &BytesStart) {
    if nombre == "enclosure" {
        let a = attrs(e);
        if item.enclosure_url.is_none()
            && let Some(url) = attr(&a, "url")
            && es_url_http(url)
        {
            item.enclosure_url = Some(url.to_owned());
        }
        if item.enclosure_type.is_none()
            && let Some(mime) = attr(&a, "type")
        {
            item.enclosure_type = Some(mime.to_owned());
        }
        if item.enclosure_length.is_none()
            && let Some(len) = attr(&a, "length").and_then(|v| v.parse::<u64>().ok())
            && len > 0
        {
            item.enclosure_length = Some(len);
        }
    } else if nombre == "link" {
        let a = attrs(e);
        let rel = attr(&a, "rel").unwrap_or("");
        let mime = attr(&a, "type");
        let es_torrent = mime.is_some_and(|t| t.to_ascii_lowercase().contains("bittorrent"));
        // Los catálogos OPDS llaman «acquisition» a su adjunto.
        let es_adjunto = rel.eq_ignore_ascii_case("enclosure")
            || rel.starts_with("http://opds-spec.org/acquisition");
        if (es_adjunto || es_torrent)
            && item.enclosure_url.is_none()
            && let Some(href) = attr(&a, "href")
            && es_url_http(href)
        {
            item.enclosure_url = Some(href.to_owned());
            item.enclosure_type = mime.map(str::to_owned);
            item.enclosure_length = attr(&a, "length")
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|&n| n > 0);
        }
    }
}

/// Extrae los items de un feed RSS 2.0/Atom (perdona XML sucio, decodifica entidades XML y
/// captura `enclosure`, `link rel="enclosure"` y el adjunto de OPDS). Err si la raíz no es un feed o el cuerpo no
/// es XML válido.
pub(crate) fn rss_items(texto: &str) -> Result<Vec<RssItem>, String> {
    let mut reader = Reader::from_str(texto);
    {
        let c = reader.config_mut();
        c.check_end_names = false;
        c.allow_unmatched_ends = true;
    }
    let mut raiz = false;
    let mut item: Option<RssItem> = None;
    let mut actual: Option<String> = None;
    let mut buf = String::new();
    let mut items: Vec<RssItem> = Vec::new();
    loop {
        let evento = match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(e) => e,
            Err(e) => {
                if items.is_empty() && item.is_none() && !raiz {
                    return Err(format!("el cuerpo no es un XML válido: {e}"));
                }
                break; // XML sucio a mitad de item: perdona hasta el fin
            }
        };
        match evento {
            Event::Start(e) => {
                let nombre = lower(e.local_name().as_ref());
                if !raiz {
                    raiz = true;
                    match nombre.as_str() {
                        "rss" | "feed" | "rdf" | "channel" => {}
                        otro => return Err(format!("no es un feed (empieza con <{otro}>)")),
                    }
                } else if nombre == "item" || nombre == "entry" {
                    if let Some(prev) = item.take() {
                        items.push(prev);
                    }
                    item = Some(RssItem::default());
                    actual = None;
                    buf.clear();
                } else if let Some(it) = item.as_mut() {
                    capturar_enclosure(it, &nombre, &e);
                    actual = Some(nombre);
                    buf.clear();
                }
            }
            Event::Empty(e) => {
                let nombre = lower(e.local_name().as_ref());
                if !raiz {
                    raiz = true;
                    match nombre.as_str() {
                        "rss" | "feed" | "rdf" | "channel" => {}
                        otro => return Err(format!("no es un feed (empieza con <{otro}>)")),
                    }
                } else if let Some(it) = item.as_mut() {
                    capturar_enclosure(it, &nombre, &e);
                    if actual.as_deref() == Some(nombre.as_str()) {
                        asignar(it, &nombre, String::new());
                        actual = None;
                    }
                }
            }
            Event::Text(t) => {
                if item.is_some() && actual.is_some() {
                    buf.push_str(&t.xml10_content());
                }
            }
            Event::CData(t) => {
                if item.is_some() && actual.is_some() {
                    buf.push_str(&t);
                }
            }
            Event::GeneralRef(r) => {
                if item.is_some() && actual.is_some() {
                    let nombre: &str = &r;
                    match r.resolve_char_ref() {
                        Ok(Some(c)) => buf.push(c),
                        _ => match quick_xml::escape::resolve_predefined_entity(nombre) {
                            Some(v) => buf.push_str(v),
                            None => match nombre {
                                "nbsp" => buf.push(' '),
                                _ => {
                                    buf.push('&');
                                    buf.push_str(nombre);
                                    buf.push(';');
                                }
                            },
                        },
                    }
                }
            }
            Event::End(e) => {
                let nombre = lower(e.local_name().as_ref());
                if item.is_some() && actual.as_deref() == Some(nombre.as_str()) {
                    let valor = buf.trim().to_owned();
                    buf.clear();
                    if let Some(it) = item.as_mut() {
                        asignar(it, &nombre, valor);
                    }
                    actual = None;
                } else if (nombre == "item" || nombre == "entry")
                    && let Some(it) = item.take()
                {
                    items.push(it);
                }
            }
            _ => {}
        }
    }
    if let Some(it) = item {
        items.push(it);
    }
    if !raiz {
        return Err("el cuerpo no es un feed".to_owned());
    }
    Ok(items)
}
