//! El catálogo OPDS: los libros de la Biblioteca, para leerlos desde otro aparato con KOReader, Moon+ Reader o cualquier
//! lector que lo entienda.
//!
//! Es de la misma página y se enciende y se apaga con ella. Un lector no abre páginas ni guarda galletas: manda en cada
//! petición un usuario, que da igual, y una clave. La clave la enseña el Mac al emparejar, vale una vez para pedir
//! permiso y, con un sí, queda como la llave de un aparato más de la lista: se quita desde ahí y caduca igual. Con ella
//! solo se leen libros.

use base64::Engine as _;
use hyper::body::Incoming;
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue, USER_AGENT, WWW_AUTHENTICATE};
use hyper::{Method, Request, StatusCode};
use undaload_engines::compartir::codificar_url;
use undaload_idioma::{t, tf};

use super::llaves::{self, Llave, Pase};
use super::{Libro, Servible, Yo, servir};
use crate::escucha::{Quien, Respuesta, dato, estado, lleno};
use crate::nombres::para_xml as limpio;
use crate::vecindad::cogido;

/// Los que van en cada hoja del catálogo.
const POR_HOJA: usize = 50;
const CATALOGO: &str = "application/atom+xml;profile=opds-catalog;kind=acquisition; charset=utf-8";
const BUSCADOR: &str = "application/opensearchdescription+xml; charset=utf-8";
/// Más larga que esto no es ninguna clave.
const MAX_CLAVE: usize = 200;

/// Lo que se sabe leer en otro aparato, y cómo se le dice lo que es.
const TIPOS: [(&str, &str); 14] = [
    ("epub", "application/epub+zip"),
    ("pdf", "application/pdf"),
    ("mobi", "application/x-mobipocket-ebook"),
    ("prc", "application/x-mobipocket-ebook"),
    ("azw", "application/vnd.amazon.ebook"),
    ("azw3", "application/vnd.amazon.ebook"),
    ("fb2", "application/x-fictionbook+xml"),
    ("fbz", "application/x-zip-compressed-fb2"),
    ("djvu", "image/vnd.djvu"),
    ("cbz", "application/vnd.comicbook+zip"),
    ("cbr", "application/vnd.comicbook-rar"),
    ("txt", "text/plain"),
    ("rtf", "application/rtf"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
];

/// Qué es ese archivo para un lector. Nada si no es un libro.
#[must_use]
pub fn tipo_de_libro(nombre: &str) -> Option<&'static str> {
    let (_, extension) = nombre.rsplit_once('.')?;
    let suya = TIPOS
        .iter()
        .find(|(e, _)| extension.eq_ignore_ascii_case(e))?;
    Some(suya.1)
}

pub(super) fn es_suya(camino: &str) -> bool {
    camino == "/opds" || camino.starts_with("/opds/")
}

/// La clave que manda el lector. El usuario no cuenta: en cada programa se escribe una cosa.
fn clave_de(peticion: &Request<Incoming>) -> Option<String> {
    let dicho = peticion.headers().get(AUTHORIZATION)?.to_str().ok()?;
    let (como, junto) = dicho.split_once(' ')?;
    if !como.eq_ignore_ascii_case("basic") || junto.len() > MAX_CLAVE * 2 {
        return None;
    }
    let junto = base64::engine::general_purpose::STANDARD
        .decode(junto.trim())
        .ok()?;
    let junto = String::from_utf8(junto).ok()?;
    let (_, clave) = junto.split_once(':')?;
    Some(llaves::clave_llana(clave))
}

fn pide_la_clave() -> Respuesta {
    let mut r = estado(StatusCode::UNAUTHORIZED);
    r.headers_mut().insert(
        WWW_AUTHENTICATE,
        HeaderValue::from_static("Basic realm=\"Undaload\", charset=\"UTF-8\""),
    );
    r
}

pub(super) async fn atender(
    yo: &std::sync::Arc<Yo>,
    peticion: Request<Incoming>,
    quien: Quien,
) -> Respuesta {
    if !matches!(*peticion.method(), Method::GET | Method::HEAD) {
        return estado(StatusCode::METHOD_NOT_ALLOWED);
    }
    let clave = clave_de(&peticion);
    let Some(llave) = clave
        .clone()
        .or_else(|| super::galleta(&peticion, super::llaves::GALLETA))
    else {
        return pide_la_clave();
    };
    let (pase, renueva) = {
        let mut llaves = cogido(&yo.llaves);
        let mut pase = llaves.abre(&llave);
        let renueva = pase.as_mut().and_then(|p| p.renueva.take()).is_some();
        (pase, renueva.then(|| llaves.moviles()))
    };
    // Una vez al día se apunta que sigue viniendo.
    if let Some(moviles) = renueva {
        (yo.guardar)(moviles);
    }
    let Some(pase) = pase else {
        let agente = peticion
            .headers()
            .get(USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        let espera = clave.and_then(|c| {
            cogido(&yo.llaves).llamar_un_lector(&c, agente, quien.ip, std::time::Instant::now())
        });
        let Some((cifras, nuevo)) = espera else {
            return pide_la_clave();
        };
        if nuevo {
            yo.caduca_en(llaves::VALE_ESPERA);
            yo.publicar();
        }
        return catalogo(&en_espera(&cifras));
    };
    let corte = pase.corte.clone();
    tokio::select! {
        () = corte.cancelled() => pide_la_clave(),
        r = con_pase(yo, &peticion, pase) => r,
    }
}

async fn con_pase(yo: &Yo, peticion: &Request<Incoming>, pase: Pase) -> Respuesta {
    if matches!(pase.llave, Llave::Invitado(_) | Llave::Rezagado(_)) {
        return estado(StatusCode::NOT_FOUND);
    }
    let camino = peticion.uri().path();
    let trozos: Vec<&str> = camino.trim_matches('/').split('/').collect();
    match trozos[..] {
        ["opds"] => {
            let texto = dato(peticion, "texto").unwrap_or_default();
            let texto: String = texto.trim().chars().take(200).collect();
            let desde = dato(peticion, "desde").and_then(|d| d.parse().ok());
            let desde = desde.unwrap_or(0);
            let hay = yo.mando.libros(texto.clone(), desde, POR_HOJA).await;
            let mac = yo.vecindad.0.presentacion().alias;
            catalogo(&hoja(&mac, &texto, desde, &hay.libros, hay.total))
        }
        ["opds", "buscar.xml"] => con_tipo(BUSCADOR, como_se_busca()),
        ["opds", "portada", id] => {
            let suya = match un_libro(yo, id).await {
                Some((id, _)) => yo.mando.caratula(id).await,
                None => None,
            };
            suya.map_or_else(|| estado(StatusCode::NOT_FOUND), servir::imagen)
        }
        // Detrás va su nombre, que es como lo guardan casi todos.
        ["opds", "libro", id, _] => {
            let Some((_, que)) = un_libro(yo, id).await else {
                return estado(StatusCode::NOT_FOUND);
            };
            servir::archivo(peticion, &que, servir::Como::Llevarselo, pase.corte).await
        }
        _ => estado(StatusCode::NOT_FOUND),
    }
}

/// Con esta llave se leen libros: ni un vídeo ni una factura lo son, aunque se acierte su número.
async fn un_libro(yo: &Yo, id: &str) -> Option<(i64, Servible)> {
    let id = id.parse().ok()?;
    let que = yo.mando.libro(id).await?;
    tipo_de_libro(&que.nombre)?;
    Some((id, que))
}

fn con_tipo(tipo: &'static str, dicho: String) -> Respuesta {
    let mut r = hyper::Response::new(lleno(dicho));
    r.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(tipo));
    r
}

fn catalogo(dicho: &str) -> Respuesta {
    con_tipo(CATALOGO, dicho.to_owned())
}

fn fecha(segundos: i64) -> String {
    use time::format_description::well_known::Rfc3339;
    time::OffsetDateTime::from_unix_timestamp(segundos)
        .ok()
        .and_then(|d| d.format(&Rfc3339).ok())
        .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_owned())
}

fn como_se_busca() -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
    <OpenSearchDescription xmlns=\"http://a9.com/-/spec/opensearch/1.1/\"><ShortName>Undaload</ShortName>\
    <Description>{}</Description><InputEncoding>UTF-8</InputEncoding>\
    <Url type=\"application/atom+xml;profile=opds-catalog\" template=\"/opds?texto={{searchTerms}}\"/>\
    </OpenSearchDescription>\n",
        limpio(t!("Buscar en tus libros"))
    )
}

const ABRE: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<feed xmlns=\"http://www.w3.org/2005/Atom\" \
    xmlns:dc=\"http://purl.org/dc/terms/\" xmlns:opds=\"http://opds-spec.org/2010/catalog\">\n";

fn hoja(mac: &str, texto: &str, desde: usize, libros: &[Libro], total: usize) -> String {
    let titulo = if texto.is_empty() {
        tf!("Libros de {mac}")
    } else {
        tf!("«{texto}» en {mac}")
    };
    let en = |desde: usize| {
        let mut a = format!("/opds?desde={desde}");
        if !texto.is_empty() {
            a.push_str(&format!("&amp;texto={}", codificar_url(texto)));
        }
        a
    };
    let ultimo = libros.iter().map(|l| l.cuando).max().unwrap_or(0);
    let mut x = format!(
        "{ABRE}<id>urn:undaload:libros</id><title>{}</title><updated>{}</updated>\n\
         <link rel=\"self\" href=\"{}\" type=\"{CATALOGO}\"/>\n\
         <link rel=\"start\" href=\"/opds\" type=\"{CATALOGO}\"/>\n\
         <link rel=\"search\" href=\"/opds/buscar.xml\" type=\"application/opensearchdescription+xml\"/>\n",
        limpio(&titulo),
        fecha(ultimo),
        en(desde),
    );
    if desde > 0 {
        x.push_str(&format!(
            "<link rel=\"previous\" href=\"{}\" type=\"{CATALOGO}\"/>\n",
            en(desde.saturating_sub(POR_HOJA))
        ));
    }
    if !libros.is_empty() && desde + libros.len() < total {
        x.push_str(&format!(
            "<link rel=\"next\" href=\"{}\" type=\"{CATALOGO}\"/>\n",
            en(desde + libros.len())
        ));
    }
    for l in libros {
        x.push_str(&entrada(l));
    }
    x.push_str("</feed>\n");
    x
}

fn entrada(l: &Libro) -> String {
    let Some(tipo) = tipo_de_libro(&l.nombre) else {
        return String::new();
    };
    let mut x = format!(
        "<entry><id>urn:undaload:libro:{}</id><title>{}</title><updated>{}</updated>\n",
        l.id,
        limpio(&l.titulo),
        fecha(l.cuando)
    );
    if let Some(autor) = &l.autor {
        x.push_str(&format!(
            "<author><name>{}</name></author>\n",
            limpio(autor)
        ));
    }
    if let Some(año) = l.año {
        x.push_str(&format!("<dc:issued>{año}</dc:issued>\n"));
    }
    x.push_str(&format!(
        "<content type=\"text\">{}</content>\n",
        limpio(&l.pie)
    ));
    if l.portada {
        for rel in ["image", "image/thumbnail"] {
            x.push_str(&format!(
                "<link rel=\"http://opds-spec.org/{rel}\" href=\"/opds/portada/{}\" type=\"image/jpeg\"/>\n",
                l.id
            ));
        }
    }
    x.push_str(&format!(
        "<link rel=\"http://opds-spec.org/acquisition/open-access\" href=\"/opds/libro/{}/{}\" type=\"{tipo}\" \
         length=\"{}\"/></entry>\n",
        l.id,
        codificar_url(&undaload_engines::directa::sanear_nombre(&l.nombre)),
        l.mide
    ));
    x
}

/// Lo que ve quien aún espera un sí: un catálogo con una sola línea, que es donde sabe enseñar algo.
fn en_espera(cifras: &str) -> String {
    let titulo = limpio(&tf!("Di que sí en tu Mac: {cifras}"));
    let explica = limpio(t!(
        "Tiene que salir ese mismo número. Después, vuelve a abrir el catálogo."
    ));
    format!(
        "{ABRE}<id>urn:undaload:espera</id><title>{titulo}</title>\
         <updated>1970-01-01T00:00:00Z</updated>\n<entry><id>urn:undaload:espera:{cifras}</id>\
         <title>{titulo}</title><updated>1970-01-01T00:00:00Z</updated>\
         <content type=\"text\">{explica}</content></entry></feed>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_titulo_de_fuera_no_rompe_el_catalogo() {
        let l = Libro {
            id: 7,
            titulo: "</title><entry>\u{0} & \"x\"".to_owned(),
            autor: Some("<b>".to_owned()),
            nombre: "a b/../¿qué?.epub".to_owned(),
            portada: true,
            ..Libro::default()
        };
        let x = hoja("Mac & cía", "año <", 50, std::slice::from_ref(&l), 120);
        assert_eq!(x.matches("<entry>").count(), 1, "{x}");
        assert_eq!(x.matches("</title>").count(), 2, "{x}");
        assert!(
            x.contains("<title>«año &lt;» en Mac &amp; cía</title>"),
            "{x}"
        );
        assert!(
            x.contains("rel=\"next\" href=\"/opds?desde=51&amp;texto=a%C3%B1o%20%3C\""),
            "{x}"
        );
        assert!(
            x.contains("rel=\"previous\" href=\"/opds?desde=0&amp;"),
            "{x}"
        );
        assert!(!x.contains(".."), "{x}");
        // Lo que no es un libro no sale.
        let video = Libro {
            nombre: "peli.mkv".to_owned(),
            ..l
        };
        assert!(!hoja("Mac", "", 0, &[video], 1).contains("<entry>"));
    }
}
