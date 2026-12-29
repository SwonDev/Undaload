//! Dónde está la página siguiente de unos resultados. Se toma solo lo que dice la web: un enlace a la siguiente o el cursor
//! con el que se pide. No se prueba a sumar uno.

use reqwest::Url;
use serde_json::Value;

use super::pagina::{Marca, Pagina, tras_el_cierre};
use super::{Buscador, mismo_sitio, texto_de};
use crate::net::Response;

/// Cómo se llama el enlace cuando no lleva `rel="next"`.
const SE_LLAMA: [&str; 16] = [
    "siguiente",
    "página siguiente",
    "siguientes",
    "next",
    "next page",
    "next »",
    "next ›",
    "next >",
    "suivant",
    "weiter",
    "nächste",
    "próxima",
    "seguinte",
    "successivo",
    "下一页",
    "次へ",
];

/// La página que va detrás de esta, si la web dice cuál es.
#[must_use]
pub fn siguiente(r: &Response, direccion: &str, b: &Buscador) -> Option<String> {
    // Lo que se filtra aquí ya ha venido entero, y un formulario que se envía no tiene dirección.
    if b.entera || b.cuerpo.is_some() || r.status != 200 {
        return None;
    }
    let aqui = Url::parse(direccion).ok()?;
    let texto = texto_de(r);
    let dicha =
        r.header("link").and_then(en_la_cabecera).or_else(|| {
            match serde_json::from_str::<Value>(&texto) {
                Ok(json) => en_el_json(&json, &aqui),
                Err(_) => en_una_marca(&texto).or_else(|| por_su_nombre(&texto, &aqui)),
            }
        })?;
    let sigue = aqui.join(&dicha).ok()?;
    let vale = sigue.scheme() == aqui.scheme()
        && sigue.port() == aqui.port()
        && sigue.username().is_empty()
        && mismo_sitio(sigue.host_str()?, aqui.host_str()?)
        && sigue != aqui;
    vale.then(|| sigue.into())
}

/// `Link: <https://…?page=2>; rel="next"`.
fn en_la_cabecera(cabecera: &str) -> Option<String> {
    cabecera.split(",").find_map(|una| {
        let (donde, como) = una.trim().strip_prefix('<')?.split_once('>')?;
        let es = como.split(';').any(|p| {
            let p = p.trim().to_ascii_lowercase();
            p == "rel=next" || p == "rel=\"next\""
        });
        es.then(|| donde.to_owned())
    })
}

/// Un `<link>` o un `<a>` con `rel="next"`, en una página o en un canal.
fn en_una_marca(texto: &str) -> Option<String> {
    let mut resto = texto;
    while let Some(i) = resto.find('<') {
        resto = &resto[i..];
        let Some((m, sigue)) = Marca::leer(resto) else {
            resto = &resto[1..];
            continue;
        };
        resto = sigue;
        if !m.cierra && matches!(&*m.etiqueta, "script" | "style" | "template") {
            resto = tras_el_cierre(resto, &m.etiqueta);
            continue;
        }
        if matches!(&*m.etiqueta, "a" | "link" | "atom:link")
            && m.valor("rel")
                .is_some_and(|r| r.split_whitespace().any(|p| p.eq_ignore_ascii_case("next")))
            && let Some(donde) = m.valor("href").filter(|h| !h.trim().is_empty())
        {
            return Some(crate::texto::desescapar(donde.trim()).into_owned());
        }
    }
    None
}

/// Un enlace que se llama «Siguiente» y lleva a la misma página con otra cosa detrás.
fn por_su_nombre(texto: &str, aqui: &Url) -> Option<String> {
    let pagina = Pagina::leer(texto, aqui.as_str())?;
    pagina.enlaces().into_iter().find_map(|(donde, dice)| {
        let dice = dice.trim().to_lowercase();
        let u = Url::parse(&donde).ok()?;
        (SE_LLAMA.contains(&&*dice) && u.path() == aqui.path() && u.query() != aqui.query())
            .then_some(donde)
    })
}

/// Hasta dónde se mira: lo de dentro de cada resultado también puede llamarse «next».
const HONDO: usize = 3;

fn en_el_json(json: &Value, aqui: &Url) -> Option<String> {
    enlace_en(json, HONDO).or_else(|| cursor_en(json, HONDO).map(|(n, v)| con(aqui, n, &v)))
}

fn enlace_en(v: &Value, hondo: usize) -> Option<String> {
    let o = v.as_object().filter(|_| hondo > 0)?;
    let es_direccion = |t: &str| t.starts_with("http") || t.starts_with(['/', '?']);
    let suyo = o.get("next").and_then(|n| {
        n.as_str()
            .or_else(|| n.get("href").and_then(Value::as_str))
            .or_else(|| n.get("url").and_then(Value::as_str))
            .filter(|t| es_direccion(t))
    });
    suyo.map(str::to_owned)
        .or_else(|| o.values().find_map(|v| enlace_en(v, hondo - 1)))
}

/// El cursor y con qué nombre se manda, si dice que hay más.
fn cursor_en(v: &Value, hondo: usize) -> Option<(&'static str, String)> {
    /// Cómo lo dice cada estilo, y cómo se le devuelve.
    const PAREJAS: [(&str, &str); 6] = [
        ("endCursor", "after"),
        ("next_cursor", "cursor"),
        ("nextCursor", "cursor"),
        ("nextPageToken", "pageToken"),
        ("next_page_token", "page_token"),
        ("next_page", "page"),
    ];
    let o = v.as_object().filter(|_| hondo > 0)?;
    let se_acaba = ["hasNextPage", "has_more", "hasMore", "has_next"]
        .iter()
        .any(|k| o.get(*k) == Some(&Value::Bool(false)));
    if se_acaba {
        return None;
    }
    let suyo = PAREJAS.iter().find_map(|(dice, manda)| {
        let valor = match o.get(*dice)? {
            Value::String(t) if !t.is_empty() && t.len() <= 500 => t.clone(),
            Value::Number(n) => n.to_string(),
            _ => return None,
        };
        Some((*manda, valor))
    });
    suyo.or_else(|| o.values().find_map(|v| cursor_en(v, hondo - 1)))
}

/// La misma dirección con ese campo puesto, en lugar del que hubiera.
fn con(aqui: &Url, nombre: &str, valor: &str) -> String {
    let otros: Vec<(String, String)> = aqui
        .query_pairs()
        .filter(|(n, _)| n != nombre)
        .map(|(n, v)| (n.into_owned(), v.into_owned()))
        .collect();
    let mut u = aqui.clone();
    u.query_pairs_mut()
        .clear()
        .extend_pairs(otros)
        .append_pair(nombre, valor);
    u.into()
}

#[cfg(test)]
mod tests {
    use super::super::Forma;
    use super::*;

    const AQUI: &str = "https://catalogo.example/search?q=star";

    fn de(cuerpo: &str, cabeceras: &[(&str, &str)]) -> Option<String> {
        let r = Response {
            status: 200,
            headers: cabeceras
                .iter()
                .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
                .collect(),
            body: cuerpo.as_bytes().to_vec(),
        };
        siguiente(
            &r,
            AQUI,
            &Buscador::de(
                "https://catalogo.example/search?q={palabras+}",
                Forma::Canal,
            ),
        )
    }

    #[test]
    fn se_sigue_por_donde_dice_la_web() {
        let dos = Some("https://catalogo.example/search?q=star&page=2".to_owned());
        for html in [
            r#"<a rel="next" href="?q=star&amp;page=2">Más</a>"#,
            r#"<link rel="next" href="https://catalogo.example/search?q=star&amp;page=2">"#,
            r#"<a href="/about">Next</a><a href="/search?q=star&page=2">Siguiente</a>"#,
            r#"<?xml version="1.0"?><feed><link rel="next" href="/search?q=star&amp;page=2"/><entry/></feed>"#,
            r#"{"items":[],"links":{"next":"/search?q=star&page=2"}}"#,
            r#"{"items":[],"_links":{"next":{"href":"?q=star&page=2"}}}"#,
            r#"{"items":[],"next_page":2}"#,
        ] {
            assert_eq!(de(html, &[]), dos, "{html}");
        }
        let cabecera =
            "<https://catalogo.example/search?q=star&page=2>; rel=\"next\", </x>; rel=\"last\"";
        assert_eq!(de("[]", &[("Link", cabecera)]), dos);
        assert_eq!(
            de(
                r#"{"data":[{"id":"8"}],"pageInfo":{"endCursor":"c2","hasNextPage":true}}"#,
                &[]
            )
            .as_deref(),
            Some("https://catalogo.example/search?q=star&after=c2")
        );
    }

    #[test]
    fn si_no_lo_dice_o_lleva_a_otra_parte_se_acaba_ahi() {
        for html in [
            r#"<a href="/search?q=star&page=2">2</a>"#,
            r#"<a rel="next" href="https://otra.example/search?page=2">Next</a>"#,
            r#"<a rel="next" href="http://catalogo.example/search?q=star&page=2">Next</a>"#,
            r#"<a rel="next" href="https://catalogo.example/search?q=star">Next</a>"#,
            r#"<script>'<a rel="next" href="?page=2">'</script>"#,
            r#"{"data":[],"pageInfo":{"endCursor":"c2","hasNextPage":false}}"#,
            r#"{"items":[{"a":{"b":{"next":"/x"}}}],"next":null}"#,
            "",
        ] {
            assert_eq!(de(html, &[]), None, "{html}");
        }
    }
}
