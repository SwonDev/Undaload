//! Archivos `.metalink` y `.meta4`: de qué servidores se puede bajar lo mismo y qué huella tiene que tener.
//! Se leen los dos formatos, el de 2009 (RFC 5854) y el de antes.

use roxmltree::{Document, Node, ParsingOptions};

use crate::Result;
use crate::directa::{sanear_nombre, va_en_claro};

/// Más que esto no es una lista de enlaces.
pub const MAXIMO: usize = 2 << 20;
/// Archivos y copias de cada uno que se tienen en cuenta.
const MAX_ARCHIVOS: usize = 100;
const MAX_COPIAS: usize = 16;

/// Uno de los archivos que dice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeMetalink {
    pub nombre: String,
    pub tamano: Option<u64>,
    /// La mejor huella que da, en hexadecimal.
    pub huella: Option<String>,
    /// De dónde se baja, lo preferido primero. Las que no cifran solo están si la huella basta para saber que
    /// nadie ha cambiado el archivo.
    pub copias: Vec<String>,
}

/// ¿Es una de estas listas, por su nombre?
#[must_use]
pub fn lo_es(nombre: &str) -> bool {
    let nombre = nombre.split(['?', '#']).next().unwrap_or(nombre);
    let nombre = nombre.to_ascii_lowercase();
    nombre.ends_with(".metalink") || nombre.ends_with(".meta4")
}

/// Lee una lista.
///
/// # Errors
/// Si no se entiende o no trae ningún archivo que se pueda bajar.
pub fn leer(bytes: &[u8]) -> Result<Vec<DeMetalink>> {
    if bytes.len() > MAXIMO {
        return Err("esa lista de enlaces es demasiado grande".into());
    }
    let texto = std::str::from_utf8(bytes).map_err(|_| "esa lista de enlaces no se entiende")?;
    let opciones = ParsingOptions {
        allow_dtd: false,
        nodes_limit: 100_000,
        ..ParsingOptions::default()
    };
    let doc = Document::parse_with_options(texto, opciones)
        .map_err(|_| "esa lista de enlaces no se entiende")?;
    let lista: Vec<DeMetalink> = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "file")
        .take(MAX_ARCHIVOS)
        .filter_map(uno)
        .filter(|a| !crate::veto::alguno([a.nombre.as_str()]))
        .collect();
    if lista.is_empty() {
        return Err("esa lista no trae nada que se pueda descargar".into());
    }
    Ok(lista)
}

fn texto<'a>(n: Node<'a, '_>, nombre: &str) -> Option<&'a str> {
    n.descendants()
        .find(|h| h.tag_name().name() == nombre)?
        .text()
        .map(str::trim)
}

fn uno(n: Node<'_, '_>) -> Option<DeMetalink> {
    let nombre = n.attribute("name")?;
    // El nombre puede traer carpetas: aquí solo cuenta el último.
    let nombre = sanear_nombre(nombre.rsplit(['/', '\\']).next()?);
    // Las de `<pieces>` son de cada trozo.
    let huella = n
        .descendants()
        .filter(|h| h.tag_name().name() == "hash")
        .filter(|h| !h.ancestors().any(|p| p.tag_name().name() == "pieces"))
        .filter_map(|h| {
            let largo = match h.attribute("type")?.to_ascii_lowercase().as_str() {
                "sha-512" | "sha512" => 128,
                "sha-256" | "sha256" => 64,
                "sha-1" | "sha1" => 40,
                "md5" => 32,
                _ => return None,
            };
            let huella = h.text()?.trim().to_ascii_lowercase();
            let vale = huella.len() == largo && huella.bytes().all(|b| b.is_ascii_hexdigit());
            vale.then_some(huella)
        })
        .max_by_key(String::len);
    let segura = huella.as_ref().is_some_and(|h| h.len() >= 64);
    let mut copias: Vec<(u32, String)> = n
        .descendants()
        .filter(|u| u.tag_name().name() == "url")
        .filter_map(|u| {
            let url = u.text()?.trim();
            let cifra = url.starts_with("https://");
            if !cifra && !(segura && va_en_claro(url)) || lo_es(url) {
                return None;
            }
            // En el nuevo manda el número más bajo; en el de antes, el más alto, de 0 a 100.
            let puesto = u.attribute("priority").and_then(|p| p.parse::<u32>().ok());
            let antes = u
                .attribute("preference")
                .and_then(|p| p.parse::<u32>().ok());
            let orden = puesto.unwrap_or_else(|| antes.map_or(999_999, |p| 100 - p.min(100)));
            // Primero, las que cifran.
            Some((orden + if cifra { 0 } else { 2_000_000 }, url.to_owned()))
        })
        .collect();
    copias.sort_by_key(|(orden, _)| *orden);
    let mut unicas: Vec<String> = Vec::new();
    for (_, url) in copias {
        if !unicas.contains(&url) && unicas.len() < MAX_COPIAS {
            unicas.push(url);
        }
    }
    (!unicas.is_empty()).then(|| DeMetalink {
        nombre,
        tamano: texto(n, "size").and_then(|t| t.parse().ok()),
        huella,
        copias: unicas,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DE_AHORA: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<metalink xmlns="urn:ietf:params:xml:ns:metalink">
  <file name="../../pub/imagen.iso">
    <size>4000000</size>
    <hash type="md5">0123456789abcdef0123456789abcdef</hash>
    <hash type="sha-256">AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA</hash>
    <pieces length="262144" type="sha-256"><hash type="sha-512">bb</hash></pieces>
    <url priority="2" location="de">https://b.ejemplo.org/imagen.iso</url>
    <url priority="1">http://a.ejemplo.org/imagen.iso</url>
    <url priority="1">https://c.ejemplo.org/imagen.iso</url>
    <url priority="9">ftp://d.ejemplo.org/imagen.iso</url>
    <url priority="1">file:///etc/passwd</url>
    <metaurl mediatype="torrent">https://ejemplo.org/x.torrent</metaurl>
  </file>
</metalink>"#;

    #[test]
    fn se_leen_las_copias_en_su_orden_y_la_mejor_huella() {
        let lista = leer(DE_AHORA.as_bytes()).expect("se lee");
        let [uno] = &lista[..] else {
            panic!("{lista:?}")
        };
        assert_eq!(
            (uno.nombre.as_str(), uno.tamano),
            ("imagen.iso", Some(4_000_000))
        );
        assert_eq!(uno.huella.as_deref(), Some("a".repeat(64).as_str()));
        assert_eq!(
            uno.copias,
            [
                "https://c.ejemplo.org/imagen.iso",
                "https://b.ejemplo.org/imagen.iso",
                "http://a.ejemplo.org/imagen.iso",
                "ftp://d.ejemplo.org/imagen.iso",
            ]
        );
    }

    #[test]
    fn el_de_antes_tambien_y_sin_huella_fuerte_no_valen_las_que_no_cifran() {
        let antes = r#"<metalink version="3.0" xmlns="http://www.metalinker.org/"><files>
            <file name="a.zip"><verification><hash type="md5">0123456789abcdef0123456789abcdef</hash></verification>
            <resources><url type="http" preference="100">http://a.ejemplo.org/a.zip</url>
            <url type="http" preference="10">https://b.ejemplo.org/a.zip</url>
            <url type="http" preference="90">https://c.ejemplo.org/a.zip</url></resources></file>
            <file name="solo.zip"><resources><url>http://a.ejemplo.org/s.zip</url></resources></file>
            </files></metalink>"#;
        let lista = leer(antes.as_bytes()).expect("se lee");
        assert_eq!(lista.len(), 1, "{lista:?}");
        assert_eq!(
            lista[0].copias,
            ["https://c.ejemplo.org/a.zip", "https://b.ejemplo.org/a.zip"]
        );
    }

    #[test]
    fn lo_que_no_vale_se_dice() {
        let bomba = r#"<!DOCTYPE m [<!ENTITY a "aaaa">]><metalink><file name="a"/></metalink>"#;
        for malo in ["", "hola", bomba, "<metalink></metalink>"] {
            assert!(leer(malo.as_bytes()).is_err(), "{malo}");
        }
        assert!(lo_es("https://a.ejemplo.org/x.META4?m=1"));
        assert!(!lo_es("https://a.ejemplo.org/meta4.zip"));
    }
}
