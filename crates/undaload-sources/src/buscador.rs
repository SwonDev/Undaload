//! Buscar en internet sin depender de nadie: se pregunta a varios a la vez, se junta lo que repiten y se ordena por lo que coincide. Aquí
//! se lee lo que contesta cada uno; quién sale a la red lo decide quien llama.

use reqwest::Url;
use serde_json::Value;

use crate::propio::Sale;
use crate::rank;

/// Lo que se cuenta de cada una.
const RESUMEN: usize = 280;
/// En la fusión, cuánto pesa ir el primero de una lista.
const PUESTO: f32 = 12.0;

/// Un sitio al que se le pregunta directamente, sin buscador.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Directo {
    Wikipedia,
    Archivo,
    GitHub,
    DuckDuckGo,
}

impl Directo {
    pub const TODOS: [Self; 4] = [
        Self::DuckDuckGo,
        Self::Wikipedia,
        Self::Archivo,
        Self::GitHub,
    ];

    /// Cómo se llama.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Wikipedia => "Wikipedia",
            Self::Archivo => "Internet Archive",
            Self::GitHub => "GitHub",
            Self::DuckDuckGo => "DuckDuckGo",
        }
    }

    /// La dirección con la que se le pregunta. `idioma`, con su código: «es».
    #[must_use]
    pub fn pregunta(self, que: &str, idioma: &str) -> String {
        let idioma = match idioma {
            "en" | "es" | "zh" | "fr" | "de" | "it" | "pt" | "ca" | "gl" | "eu" | "ja" => idioma,
            _ => "en",
        };
        let (base, campos): (String, Vec<(&str, &str)>) = match self {
            Self::Wikipedia => (
                format!("https://{idioma}.wikipedia.org/w/api.php"),
                vec![
                    ("action", "query"),
                    ("list", "search"),
                    ("srlimit", "4"),
                    ("format", "json"),
                    ("srsearch", que),
                ],
            ),
            Self::Archivo => (
                "https://archive.org/advancedsearch.php".to_owned(),
                vec![
                    ("fl[]", "identifier,title,mediatype,description"),
                    ("rows", "4"),
                    ("output", "json"),
                    ("sort[]", "downloads desc"),
                    ("q", que),
                ],
            ),
            Self::GitHub => (
                "https://api.github.com/search/repositories".to_owned(),
                vec![("per_page", "4"), ("q", que)],
            ),
            Self::DuckDuckGo => (
                "https://lite.duckduckgo.com/lite/".to_owned(),
                vec![("q", que)],
            ),
        };
        Url::parse_with_params(&base, campos).map_or(base, Into::into)
    }

    /// Lo que ha contestado. Nada, si no trae nada o quiere ver a una persona.
    #[must_use]
    pub fn leer(self, cuerpo: &str, direccion: &str) -> Vec<Sale> {
        if self == Self::DuckDuckGo {
            let texto = crate::leida::leer("text/html", cuerpo, direccion);
            let texto = texto.map(|l| l.texto).unwrap_or_default();
            return crate::propio::lo_que_sale(cuerpo, direccion, &texto, 12).unwrap_or_default();
        }
        let v: Value = serde_json::from_str(cuerpo).unwrap_or_default();
        let filas = match self {
            Self::Wikipedia => &v["query"]["search"],
            Self::Archivo => &v["response"]["docs"],
            _ => &v["items"],
        };
        let una = |f: &Value| {
            let de = |campo: &str| match &f[campo] {
                Value::Array(v) => v.first().and_then(Value::as_str).unwrap_or_default(),
                v => v.as_str().unwrap_or_default(),
            };
            let (direccion, titulo, resumen) = match self {
                Self::Wikipedia => {
                    let servidor = Url::parse(direccion).ok()?;
                    let mut ficha = servidor.join("/wiki/").ok()?;
                    ficha
                        .path_segments_mut()
                        .ok()?
                        .pop_if_empty()
                        .push(&de("title").replace(' ', "_"));
                    (ficha.to_string(), de("title"), de("snippet"))
                }
                Self::Archivo => (
                    format!("https://archive.org/details/{}", de("identifier")),
                    de("title"),
                    de("description"),
                ),
                _ => (
                    de("html_url").to_owned(),
                    de("full_name"),
                    de("description"),
                ),
            };
            (!titulo.is_empty()).then(|| Sale {
                direccion,
                titulo: titulo.to_owned(),
                resumen: sin_marcas(resumen),
            })
        };
        filas
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(una)
            .collect()
    }
}

fn sin_marcas(texto: &str) -> String {
    let mut dice = String::new();
    let mut dentro = false;
    for c in texto.chars() {
        match c {
            '<' => dentro = true,
            '>' if dentro => dentro = false,
            _ if !dentro => dice.push(c),
            _ => {}
        }
    }
    let dice = crate::texto::desescapar(&dice);
    let dice = dice.split_whitespace().collect::<Vec<_>>().join(" ");
    dice.chars().take(RESUMEN).collect()
}

/// Con qué se reconoce la misma página en dos listas.
fn misma(direccion: &str) -> String {
    let sin = direccion.split(['#', '?']).next().unwrap_or(direccion);
    let sin = sin.split_once("://").map_or(sin, |(_, r)| r);
    let sin = sin.trim_start_matches("www.").trim_end_matches('/');
    // Las que se distinguen por lo que va detrás de «?» siguen siendo distintas.
    match direccion.split_once('?') {
        Some((_, mas)) => format!("{sin}?{mas}").to_lowercase(),
        None => sin.to_lowercase(),
    }
}

/// Junta lo de varios. Delante, lo que traen más y lo que más se parece a lo pedido; lo de un sitio directo que no hable de eso se cae.
#[must_use]
pub fn juntar(que: &str, listas: Vec<(bool, Vec<Sale>)>, tope: usize) -> Vec<Sale> {
    let claves = rank::palabras_clave(que);
    let coincide = |s: &Sale| {
        if claves.is_empty() {
            return 1.0;
        }
        let suyas = rank::palabras_clave(&format!("{} {}", s.titulo, s.resumen));
        let hay = claves.iter().filter(|c| suyas.contains(c)).count();
        hay as f32 / claves.len() as f32
    };
    let mut juntas: Vec<(f32, Sale)> = Vec::new();
    for (directo, lista) in listas {
        for (n, s) in lista.into_iter().enumerate() {
            let parecido = coincide(&s);
            // Un buscador entiende lo que se le pide con otras palabras; un sitio suelto da lo que tenga.
            if directo && parecido < 0.6 {
                continue;
            }
            let puntos = 1.0 / (PUESTO + n as f32) + parecido * 0.05;
            let ya = juntas
                .iter_mut()
                .find(|(_, o)| misma(&o.direccion) == misma(&s.direccion));
            match ya {
                Some((suyos, otra)) => {
                    *suyos += puntos;
                    if otra.resumen.len() < s.resumen.len() {
                        otra.resumen = s.resumen;
                    }
                }
                None => juntas.push((puntos, s)),
            }
        }
    }
    juntas.sort_by(|a, b| b.0.total_cmp(&a.0));
    juntas.into_iter().take(tope).map(|(_, s)| s).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sale(direccion: &str, titulo: &str) -> Sale {
        Sale {
            direccion: direccion.to_owned(),
            titulo: titulo.to_owned(),
            resumen: String::new(),
        }
    }

    #[test]
    fn se_junta_lo_repetido_y_delante_va_lo_que_traen_mas() {
        let uno = vec![
            sale("https://a.example/x", "Horario del museo"),
            sale("https://b.example/", "Museo: horario"),
        ];
        let otro = vec![
            sale("https://www.b.example", "El horario del museo"),
            sale("https://c.example/", "Tienda"),
        ];
        let suelto = vec![sale("https://d.example/", "Otra cosa")];
        let hay = juntar(
            "horario museo",
            vec![
                (false, uno),
                (false, otro),
                (true, suelto),
                (false, Vec::new()),
            ],
            8,
        );
        let donde: Vec<&str> = hay.iter().map(|s| s.direccion.as_str()).collect();
        assert_eq!(
            donde,
            [
                "https://b.example/",
                "https://a.example/x",
                "https://c.example/"
            ]
        );
    }

    #[test]
    fn cada_sitio_se_lee_a_su_manera() {
        let w = r#"{"query":{"search":[{"title":"Museo del Prado","snippet":"El <span class=\"searchmatch\">Museo</span> &amp; sus salas"}]}}"#;
        let hay = Directo::Wikipedia.leer(w, &Directo::Wikipedia.pregunta("museo prado", "es"));
        assert_eq!(
            hay[0].direccion,
            "https://es.wikipedia.org/wiki/Museo_del_Prado"
        );
        assert_eq!(hay[0].resumen, "El Museo & sus salas");
        let a = r#"{"response":{"docs":[{"identifier":"metropolis","title":["Metropolis"],"description":"1927"}]}}"#;
        let hay = Directo::Archivo.leer(a, "https://archive.org/");
        assert_eq!(hay[0].direccion, "https://archive.org/details/metropolis");
        let g = r#"{"items":[{"full_name":"a/b","html_url":"https://github.com/a/b","description":null}]}"#;
        assert_eq!(Directo::GitHub.leer(g, "https://api.github.com/").len(), 1);
        assert!(
            Directo::GitHub
                .leer("no es json", "https://api.github.com/")
                .is_empty()
        );
        assert!(
            Directo::Archivo
                .pregunta("a&b=c", "es")
                .contains("a%26b%3Dc")
        );
    }
}
