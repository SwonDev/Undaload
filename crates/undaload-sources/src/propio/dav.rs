//! Lo que contesta un servidor WebDAV cuando se le pregunta qué hay en una carpeta (RFC 4918).

use reqwest::Url;

use super::carpetas::Entrada;
use super::pagina::{Marca, limpio};

/// Lo que se le manda: solo lo que se usa.
pub const PREGUNTA: &str = r#"<?xml version="1.0" encoding="utf-8"?><propfind xmlns="DAV:"><prop><resourcetype/><getcontentlength/><displayname/></prop></propfind>"#;
const CABEN: usize = 20_000;

/// Lo que hay justo dentro de `carpeta`. Lo que diga de otro sitio no cuenta.
#[must_use]
pub fn leer(xml: &str, carpeta: &str) -> Option<Vec<Entrada>> {
    let base = Url::parse(carpeta).ok()?;
    let raiz = base.as_str().trim_end_matches('/').to_owned() + "/";
    let mut entradas = Vec::new();
    let mut es = false;
    let (mut href, mut nombre, mut tamano, mut coleccion) = (None, None, None, false);
    let mut resto = xml;
    while let Some(i) = resto.find('<') {
        resto = &resto[i..];
        let Some((m, sigue)) = Marca::leer(resto) else {
            resto = &resto[1..];
            continue;
        };
        resto = sigue;
        let etiqueta = m.etiqueta.rsplit(':').next().unwrap_or_default().to_owned();
        es |= etiqueta == "multistatus";
        let valor = || limpio(&resto[..resto.find('<').unwrap_or(resto.len())]);
        match (&*etiqueta, m.cierra) {
            ("response", false) => (href, nombre, tamano, coleccion) = (None, None, None, false),
            ("href", false) if href.is_none() => href = Some(valor()),
            ("displayname", false) if !m.sola => nombre = Some(valor()),
            ("getcontentlength", false) if !m.sola => tamano = valor().parse().ok(),
            ("collection", false) => coleccion = true,
            ("response", true) => {
                let Some(url) = href.take().and_then(|h| base.join(&h).ok()) else {
                    continue;
                };
                let entera = url.as_str().to_owned();
                let Some(dentro) = entera.strip_prefix(&raiz) else {
                    continue;
                };
                let solo = dentro.trim_end_matches('/');
                if solo.is_empty() || solo.contains('/') || entradas.len() >= CABEN {
                    continue;
                }
                let suyo = nombre
                    .take()
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| limpio(&crate::magnet::decodificar(solo)));
                entradas.push(Entrada {
                    nombre: suyo.chars().take(super::pagina::MAX_TITULO).collect(),
                    url: if coleccion {
                        format!("{raiz}{solo}/")
                    } else {
                        entera.clone()
                    },
                    carpeta: coleccion,
                    tamano: tamano.filter(|_| !coleccion),
                });
            }
            _ => {}
        }
    }
    es.then_some(entradas)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_lee_lo_de_dentro_y_nada_de_otro_sitio() {
        let una = |h: &str, mas: &str| {
            format!(
                "<D:response><D:href>{h}</D:href><D:propstat><D:prop>{mas}</D:prop></D:propstat></D:response>"
            )
        };
        let xml = format!(
            "<?xml version=\"1.0\"?><D:multistatus xmlns:D=\"DAV:\">{}{}{}{}{}</D:multistatus>",
            una("/dav/", "<D:resourcetype><D:collection/></D:resourcetype>"),
            una(
                "/dav/M%C3%BAsica",
                "<D:resourcetype><D:collection/></D:resourcetype>"
            ),
            una(
                "/dav/faros%20y%20m%C3%A1s.epub",
                "<D:getcontentlength>1234</D:getcontentlength><D:resourcetype/>"
            ),
            una("https://otra.example/dav/x.epub", ""),
            una("/dav/../fuera.epub", ""),
        );
        let hay = leer(&xml, "https://a.org/dav/").expect("es WebDAV");
        let [musica, faros] = &hay[..] else {
            panic!("{hay:?}")
        };
        assert!(musica.carpeta && musica.url == "https://a.org/dav/M%C3%BAsica/");
        assert_eq!(
            (&*faros.nombre, faros.tamano),
            ("faros y más.epub", Some(1_234))
        );
        assert_eq!(leer("<html></html>", "https://a.org/"), None);
        let _ = leer(&"<response><href>/".repeat(50_000), "https://a.org/");
    }
}
