//! Cómo se llama de verdad un libro o un disco y de quién es: para corregir los que ya se tienen. Los libros, de Open
//! Library; los discos, de `MusicBrainz` (CC0). Solo se pregunta cuando lo pide la persona.

use serde_json::Value;

use super::{año_en, leer, legible, lista, texto};
use crate::autoria::pedir;
use crate::magnet::encode_component;
use crate::net::transport::HttpTransport;

/// Entre las que se da a elegir.
const CUANTAS: usize = 8;

/// Un libro o un disco publicado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edicion {
    pub titulo: String,
    /// Quien lo escribe o lo canta; varios, con comas.
    pub autor: String,
    pub año: Option<u16>,
}

/// Los libros que se llaman así. `autor` puede ir vacío.
///
/// # Errors
/// Si no contestan o no se entiende.
pub async fn libros(
    red: &dyn HttpTransport,
    titulo: &str,
    autor: &str,
) -> Result<Vec<Edicion>, String> {
    let mut url = format!(
        "https://openlibrary.org/search.json?title={}&limit=20&fields=title,author_name,first_publish_year",
        encode_component(titulo)
    );
    if !autor.trim().is_empty() {
        url.push_str(&format!("&author={}", encode_component(autor)));
    }
    leer_libros(&pedir(red, url).await?)
}

/// Los discos que se llaman así. `autor` puede ir vacío.
///
/// # Errors
/// Si no contestan o no se entiende.
pub async fn discos(
    red: &dyn HttpTransport,
    titulo: &str,
    autor: &str,
) -> Result<Vec<Edicion>, String> {
    // Entre comillas se busca el nombre entero; las de dentro, y lo que va detrás de una barra, serían órdenes.
    let limpio = |t: &str| t.replace(['"', '\\'], " ");
    let mut consulta = format!("releasegroup:\"{}\"", limpio(titulo));
    if !autor.trim().is_empty() {
        consulta.push_str(&format!(" AND artist:\"{}\"", limpio(autor)));
    }
    let url = format!(
        "https://musicbrainz.org/ws/2/release-group?query={}&limit=20&fmt=json",
        encode_component(&consulta)
    );
    leer_discos(&pedir(red, url).await?)
}

fn leer_libros(cuerpo: &str) -> Result<Vec<Edicion>, String> {
    let v = leer(cuerpo)?;
    Ok(sin_repetir(lista(&v, "docs").map(|d| {
        Edicion {
            titulo: legible(d, "title"),
            autor: lista(d, "author_name")
                .filter_map(Value::as_str)
                .take(3)
                .collect::<Vec<_>>()
                .join(", "),
            año: d
                .get("first_publish_year")
                .and_then(Value::as_u64)
                .and_then(|a| u16::try_from(a).ok()),
        }
    })))
}

fn leer_discos(cuerpo: &str) -> Result<Vec<Edicion>, String> {
    let v = leer(cuerpo)?;
    // Ocupado contesta esto: no es que no haya ninguno.
    if v.get("error").is_some() {
        return Err("ahora mismo no contesta".to_owned());
    }
    Ok(sin_repetir(lista(&v, "release-groups").map(|d| {
        Edicion {
            titulo: legible(d, "title"),
            autor: lista(d, "artist-credit")
                .map(|a| legible(a, "name"))
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
            año: año_en(texto(d, "first-release-date")),
        }
    })))
}

/// Un libro sale una vez por cada edición: con el título y quién lo hizo basta.
fn sin_repetir(hay: impl Iterator<Item = Edicion>) -> Vec<Edicion> {
    let mut suyas: Vec<Edicion> = Vec::new();
    for e in hay.filter(|e| !e.titulo.is_empty()) {
        let igual =
            |x: &Edicion| x.titulo.to_lowercase() == e.titulo.to_lowercase() && x.autor == e.autor;
        if !suyas.iter().any(igual) {
            suyas.push(e);
        }
    }
    suyas.truncate(CUANTAS);
    suyas
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_leen_los_libros_y_los_discos_una_vez_cada_uno() {
        let libros = leer_libros(
            r#"{"docs":[
                {"title":"La Regenta","author_name":["Leopoldo Alas"],"first_publish_year":1884},
                {"title":"La regenta","author_name":["Leopoldo Alas"],"first_publish_year":1901},
                {"title":"","author_name":["Nadie"]},
                {"title":"Regenta"}]}"#,
        )
        .expect("se entiende");
        let suya = |titulo: &str, autor: &str, año| Edicion {
            titulo: titulo.into(),
            autor: autor.into(),
            año,
        };
        assert_eq!(
            libros,
            [
                suya("La Regenta", "Leopoldo Alas", Some(1884)),
                suya("Regenta", "", None)
            ]
        );
        let discos = leer_discos(
            r#"{"release-groups":[{"title":"Little Girl Blue","first-release-date":"1959-02",
                "artist-credit":[{"name":"Nina Simone"}]}]}"#,
        )
        .expect("se entiende");
        assert_eq!(
            discos,
            [suya("Little Girl Blue", "Nina Simone", Some(1959))]
        );
        assert!(leer_discos(r#"{"error":"busy"}"#).is_err());
        // Desde el 19 de enero de 2027 las relaciones y las etiquetas vienen de otra forma: da igual.
        let despues = leer_discos(
            r#"{"release-groups":[{"title":"Little Girl Blue","first-release-date":"1959-02","tags":[{"name":"jazz"}],
                "relations":[{"target-type":"artist","artist":{"name":"Otra"}}],
                "artist-credit":[{"name":"Nina Simone"}]}]}"#,
        );
        assert_eq!(despues.expect("se entiende"), discos);
        assert!(leer_libros("<html>").is_err() && leer_discos("[]").expect("vacío").is_empty());
    }
}
