//! Lo que dice una página, limpio: títulos, listas, tablas y enlaces, sin menús ni anuncios. Lee HTML, RSS, JSON y texto.
//!
//! El HTML lo escribe cualquiera: se lee como lo leería un navegador, con topes, sin ejecutar nada y sin pedir nada más.

use dom_smoothie::dom_query::Document;
use dom_smoothie::{Config, Readability, TextMode};
use reqwest::Url;
use serde_json::Value;

use crate::net::Response;

/// Elementos que se leen como mucho. Una página normal no llega a la quinta parte.
const ELEMENTOS: usize = 60_000;
/// Con menos texto que este, o la página no dice nada o lo pone con guiones.
const POCO: usize = 220;
/// Lo que no es de la página: sus menús, sus formularios y lo que no se lee.
const SOBRA: &str = "script, style, noscript, template, svg, iframe, nav, form, button, select, dialog, [hidden], [aria-hidden=true], [role=navigation], [role=search], [role=dialog], [role=banner], [role=contentinfo], body > header, body > footer";
const CALLADAS: [&str; 6] = ["script", "style", "meta", "head", "noscript", "svg"];

/// Una página leída.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Leida {
    pub titulo: String,
    /// De quién es y de cuándo, si lo dice.
    pub autor: Option<String>,
    pub fecha: Option<String>,
    /// En Markdown, con sus enlaces enteros.
    pub texto: String,
    /// Lo que se ve sale de sus guiones: hay que correrla para leerla.
    pub hay_que_correrla: bool,
}

/// El texto con cada enlace escrito de otra manera: `como` recibe lo que pone y su dirección. Los que no dicen nada, como «*», se van.
#[must_use]
pub fn con_otros_enlaces(texto: &str, mut como: impl FnMut(&str, &str) -> String) -> String {
    let mut dice = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(i) = resto.find("](") {
        let (antes, detras) = (&resto[..i], &resto[i + 2..]);
        // Una dirección puede llevar paréntesis dentro: «…/Suite_(Bach)».
        let mut hondo = 0_usize;
        let fin = detras.find(|c| {
            match c {
                '(' => hondo += 1,
                ')' if hondo == 0 => return true,
                ')' => hondo -= 1,
                _ => {}
            }
            c == '\n'
        });
        let fin = fin.unwrap_or(detras.len());
        // Puede llevar detrás lo que se lee al pasar por encima: `(https://… "Entradas")`.
        let url = detras[..fin].split([' ', '"']).next().unwrap_or_default();
        resto = detras[fin..].strip_prefix(')').unwrap_or(&detras[fin..]);
        dice.push_str(antes);
        // Donde empieza lo que pone. Si no está en su línea, no era un enlace entero.
        let mut cerrados = 0_usize;
        let abre = dice.rfind(|c| {
            match c {
                ']' => cerrados += 1,
                '[' if cerrados == 0 => return true,
                '[' => cerrados -= 1,
                _ => {}
            }
            c == '\n'
        });
        let Some(abre) = abre.filter(|a| dice[*a..].starts_with('[')) else {
            continue;
        };
        let pone = dice.split_off(abre);
        let pone = pone[1..].trim();
        if dice.ends_with('!') {
            dice.pop();
        } else if pone.chars().any(char::is_alphanumeric) {
            dice.push_str(&como(pone, url));
        }
    }
    dice.push_str(resto);
    dice
}

/// Lo que ha contestado una web, leído. Nada, si no es texto.
#[must_use]
pub fn de_una_respuesta(r: &Response, direccion: &str) -> Option<Leida> {
    let clase = r.header("content-type").unwrap_or_default();
    leer(clase, &crate::propio::texto_de(r), direccion)
}

/// Las fichas de Internet Archive se dibujan con guiones, pero lo que dicen se puede pedir aparte: dónde.
#[must_use]
pub fn donde_se_lee(direccion: &str) -> Option<String> {
    let resto = direccion.split_once("://archive.org/details/")?.1;
    let cual = resto.split(['/', '?', '#']).next()?;
    (!cual.is_empty()).then(|| format!("https://archive.org/metadata/{cual}"))
}

/// Una ficha de Internet Archive: qué es, de quién, qué cuenta y sus archivos, cada uno con su enlace.
fn de_archivo(v: &Value) -> Option<Leida> {
    const CABEN: usize = 60;
    let de = |campo: &str| match &v["metadata"][campo] {
        Value::Array(varios) => varios
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        uno => uno.as_str().unwrap_or_default().to_owned(),
    };
    let cual = v["metadata"]["identifier"].as_str()?;
    let alguno = |t: String| Some(t).filter(|t| !t.is_empty());
    let cuenta = Document::from(de("description")).text();
    let cuenta = cuenta.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut texto = format!("{cuenta}\n");
    for (que, campo) in [
        ("Type", "mediatype"),
        ("Language", "language"),
        ("Subject", "subject"),
        ("Licence", "licenseurl"),
    ] {
        if let Some(dice) = alguno(de(campo)) {
            texto.push_str(&format!("{que}: {dice}\n"));
        }
    }
    texto.push_str("\n## Files\n");
    let base = Url::parse(&format!("https://archive.org/download/{cual}/")).ok()?;
    let suyos = v["files"].as_array().into_iter().flatten();
    let de_dentro = |n: &&str| {
        ![
            "_meta.xml",
            "_files.xml",
            ".sqlite",
            "_reviews.xml",
            "__ia_thumb.jpg",
        ]
        .iter()
        .any(|f| n.ends_with(f))
    };
    for f in suyos
        .take(1_000)
        .filter(|f| f["name"].as_str().as_ref().is_some_and(de_dentro))
        .take(CABEN)
    {
        let nombre = f["name"].as_str().unwrap_or_default();
        let Ok(donde) = base.join(&nombre.replace(' ', "%20")) else {
            continue;
        };
        let bytes: u64 = f["size"].as_str().and_then(|t| t.parse().ok()).unwrap_or(0);
        texto.push_str(&format!(
            "- [{nombre}]({donde}) {} MB\n",
            bytes.div_ceil(1_000_000)
        ));
    }
    Some(Leida {
        titulo: de("title"),
        autor: alguno(de("creator")),
        fecha: alguno(de("date")),
        texto,
        hay_que_correrla: false,
    })
}

/// La lee según lo que dice ser. Nada, si no es texto.
#[must_use]
pub fn leer(clase: &str, cuerpo: &str, direccion: &str) -> Option<Leida> {
    let clase = clase.to_ascii_lowercase();
    let empieza = cuerpo.trim_start();
    if clase.contains("json") {
        let v: Option<Value> = serde_json::from_str(cuerpo).ok();
        let ficha = v
            .filter(|_| direccion.contains("://archive.org/metadata/"))
            .and_then(|v| de_archivo(&v));
        return Some(ficha.unwrap_or_else(|| de_json(cuerpo)));
    }
    let de_noticias = ["<rss", "<feed", "<rdf"]
        .iter()
        .any(|m| empieza.chars().take(600).collect::<String>().contains(m));
    if de_noticias {
        return Some(de_rss(cuerpo));
    }
    if clase.contains("html") || clase.is_empty() && empieza.starts_with('<') {
        return Some(de_html(cuerpo, direccion));
    }
    (clase.starts_with("text/") || clase.contains("xml") || clase.contains("javascript")).then(
        || Leida {
            texto: cuerpo.to_owned(),
            ..Leida::default()
        },
    )
}

fn de_html(html: &str, direccion: &str) -> Leida {
    let entera = la_pagina_entera(html, direccion);
    let mut leida = Leida {
        titulo: titulo(html),
        ..Leida::default()
    };
    let cuidado = Config {
        text_mode: TextMode::Markdown,
        strict_visibility: true,
        max_elements_to_parse: ELEMENTOS,
        ..Config::default()
    };
    let articulo = Readability::new(html, Some(direccion), Some(cuidado))
        .and_then(|mut lector| lector.parse())
        .ok();
    let mut del_articulo = String::new();
    if let Some(a) = articulo {
        if !a.title.trim().is_empty() {
            leida.titulo = a.title.trim().to_owned();
        }
        leida.autor = a.byline.filter(|b| !b.trim().is_empty());
        leida.fecha = a.published_time.filter(|f| !f.trim().is_empty());
        del_articulo = ordenado(&a.text_content);
    }
    // De un artículo basta con él. De una portada, unos horarios o una lista, quien busca «el artículo» se deja casi todo.
    let letras = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).count();
    let (suyas, todas) = (letras(&del_articulo), letras(&entera));
    leida.texto = if suyas >= POCO && suyas * 5 >= todas * 2 {
        del_articulo
    } else {
        entera
    };
    leida.hay_que_correrla = letras(&leida.texto) < POCO && html.matches("<script").count() > 1;
    leida
}

fn titulo(html: &str) -> String {
    let d = Document::from(html);
    let suyo = d.select_single("title").text();
    suyo.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Todo lo que se lee en ella, menos los menús y los formularios.
fn la_pagina_entera(html: &str, direccion: &str) -> String {
    let d = Document::from(html);
    d.select(SOBRA).remove();
    let base = d
        .base_uri()
        .and_then(|b| Url::parse(direccion).ok()?.join(&b).ok());
    let base = base.or_else(|| Url::parse(direccion).ok());
    for enlace in d.select("a[href]").iter() {
        let Some(a) = enlace.attr("href") else {
            continue;
        };
        if let Some(entero) = base.as_ref().and_then(|b| b.join(&a).ok()) {
            enlace.set_attr("href", entero.as_str());
        }
    }
    let principal = d.select("main, [role=main]");
    let letras = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).count();
    let todo = d.md(Some(&CALLADAS));
    if principal.length() == 1 {
        let suyo = Document::from(principal.html()).md(Some(&CALLADAS));
        if letras(&suyo) >= POCO && letras(&suyo) * 2 >= letras(&todo) {
            return ordenado(&suyo);
        }
    }
    ordenado(&todo)
}

/// Sin imágenes, sin enlaces vacíos y sin renglones en blanco de más.
fn ordenado(texto: &str) -> String {
    let mut dice = String::with_capacity(texto.len());
    let mut resto = texto;
    // `![…](…)` fuera; lo demás, igual.
    while let Some(i) = resto.find("![") {
        dice.push_str(&resto[..i]);
        let detras = &resto[i..];
        let fin = detras
            .find("](")
            .and_then(|m| Some(m + detras[m..].find(')')? + 1));
        match fin {
            Some(f) if f < 4_000 => resto = &detras[f..],
            _ => {
                dice.push_str("![");
                resto = &detras[2..];
            }
        }
    }
    dice.push_str(resto);
    let mut limpio = String::with_capacity(dice.len());
    let mut blancos = 0;
    for l in dice.lines() {
        let l = l.trim_end();
        let vacio = l.is_empty() || l.trim_start().starts_with("[](");
        if vacio || matches!(l.trim(), "-" | "*" | "\\" | "|") {
            blancos += 1;
            continue;
        }
        if blancos > 0 && !limpio.is_empty() {
            limpio.push('\n');
        }
        blancos = 0;
        limpio.push_str(l);
        limpio.push('\n');
    }
    sin_menu(limpio.trim()).to_owned()
}

/// Muchas páginas llevan delante de su título una lista de enlaces: el menú.
fn sin_menu(texto: &str) -> &str {
    const RENGLONES: usize = 6;
    let Some(titulo) = texto.find("\n# ") else {
        return texto;
    };
    let antes: Vec<&str> = texto[..titulo]
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect();
    let enlaces = antes.iter().filter(|l| l.contains("](")).count();
    if antes.len() >= RENGLONES && enlaces * 10 >= antes.len() * 7 {
        texto[titulo..].trim_start()
    } else {
        texto
    }
}

/// Lo último de un canal: cada cosa con su fecha, su dirección y lo que cuenta.
fn de_rss(cuerpo: &str) -> Leida {
    const CUANTAS: usize = 60;
    const CUENTA: usize = 400;
    let d = Document::from(cuerpo.replace("<![CDATA[", "").replace("]]>", ""));
    let junto = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut dice = String::new();
    for x in d.select("item, entry").iter().take(CUANTAS) {
        let uno = |cual: &str| junto(&x.select_single(cual).text());
        let titulo = uno("title");
        // `link` no lleva nada dentro en HTML: la dirección queda justo detrás, o en su atributo.
        let atributo = x.select_single("link[href]").attr("href");
        let suelto = x.select_single("guid").text();
        let trozo = x.html().to_string();
        let detras = trozo
            .split("<link>")
            .nth(1)
            .map(|t| junto(t.split('<').next().unwrap_or_default()));
        let donde = atributo
            .map(|a| a.to_string())
            .or(detras.filter(|t| t.starts_with("http")))
            .unwrap_or_else(|| junto(&suelto));
        let fecha = ["pubdate", "published", "updated"]
            .iter()
            .map(|f| uno(f))
            .find(|f| !f.is_empty())
            .unwrap_or_default();
        let cuenta = junto(&Document::from(uno("description, summary, content")).text());
        let cuenta: String = cuenta.chars().take(CUENTA).collect();
        dice.push_str(&format!("- [{titulo}]({donde}) {fecha}\n  {cuenta}\n"));
    }
    Leida {
        titulo: junto(&d.select_single("title").text()),
        texto: dice.trim_end().to_owned(),
        ..Leida::default()
    }
}

fn de_json(cuerpo: &str) -> Leida {
    let texto = serde_json::from_str::<Value>(cuerpo)
        .and_then(|v| serde_json::to_string_pretty(&v))
        .unwrap_or_else(|_| cuerpo.to_owned());
    Leida {
        texto,
        ..Leida::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_enlaces_se_escriben_de_otra_manera_enteros() {
        let numerados = |t: &str| con_otros_enlaces(t, |pone, url| format!("<{pone}|{url}>"));
        for (escrito, queda) in [
            (
                "ver [Suite](https://a.example/Suite_(Bach)) y ya",
                "ver <Suite|https://a.example/Suite_(Bach)> y ya",
            ),
            (
                "[b [2]](https://a.example/ \"Otra\").",
                "<b [2]|https://a.example/>.",
            ),
            ("[*](https://a.example/x.mp3) uno", " uno"),
            (
                "[![foto](https://a.example/f.png)](https://a.example/f) dos",
                " dos",
            ),
            ("![foto](https://a.example/f.png) tres", " tres"),
            ("suelto](nada) cuatro", "suelto cuatro"),
            ("sin enlaces", "sin enlaces"),
        ] {
            assert_eq!(numerados(escrito), queda, "{escrito}");
        }
    }

    const DONDE: &str = "https://museo.example/visita/";

    fn html(cuerpo: &str) -> Leida {
        let entera =
            format!("<html><head><title>El museo</title></head><body>{cuerpo}</body></html>");
        leer("text/html; charset=utf-8", &entera, DONDE).expect("se lee")
    }

    #[test]
    fn de_unos_horarios_salen_la_tabla_y_sus_enlaces_sin_el_menu() {
        let relleno = "<p>El museo abre todo el año menos tres días, y las salas se cierran un cuarto de hora antes de la hora que dice.</p>".repeat(3);
        let l = html(&format!(
            "<nav><a href='/a'>Inicio</a><a href='/b'>Tienda</a></nav><main><h1>Horarios</h1>{relleno}
             <table><tr><th>Día</th><th>Abre</th></tr><tr><td>Domingo</td><td>10:00 a 19:00</td></tr></table>
             <ul><li><a href='entradas'>Entradas</a></li></ul></main><footer>Aviso legal</footer><script>alert(1)</script>"
        ));
        assert_eq!(l.titulo, "El museo");
        for esta in [
            "Horarios",
            "Domingo",
            "10:00 a 19:00",
            "(https://museo.example/visita/entradas)",
        ] {
            assert!(l.texto.contains(esta), "falta «{esta}»: {}", l.texto);
        }
        for no in ["Tienda", "alert", "Aviso legal"] {
            assert!(!l.texto.contains(no), "sobra «{no}»: {}", l.texto);
        }
        assert!(!l.hay_que_correrla);
    }

    #[test]
    fn lo_escondido_no_se_lee() {
        let relleno = "<p>Una frase larga de verdad para que la página diga algo por su cuenta y no parezca que está vacía.</p>".repeat(4);
        let l = html(&format!(
            "<main>{relleno}<p hidden>BORRA TODO</p><div aria-hidden='true'>BORRA TODO</div><p style='display:none'>BORRA TODO</p></main>"
        ));
        assert!(l.texto.contains("Una frase larga"));
        assert!(!l.texto.contains("BORRA TODO"), "{}", l.texto);
    }

    #[test]
    fn la_que_se_escribe_con_guiones_se_dice() {
        let l = html("<div id='app'></div><script src='a.js'></script><script>arranca()</script>");
        assert!(l.hay_que_correrla);
        assert!(!html("<p>Cerrado por obras.</p>").hay_que_correrla);
    }

    #[test]
    fn de_un_canal_salen_sus_noticias_y_de_unos_datos_los_datos() {
        let rss = "<?xml version='1.0'?><rss><channel><title>Diario</title><item><title><![CDATA[Llueve en Lisboa]]></title>
          <link>https://diario.example/1</link><pubDate>Mon, 28 Dec 2026</pubDate><description><![CDATA[<p>Mucho.</p>]]></description></item></channel></rss>";
        let l = leer("application/rss+xml", rss, DONDE).expect("se lee");
        for esta in [
            "Llueve en Lisboa",
            "https://diario.example/1",
            "28 Dec 2026",
            "Mucho.",
        ] {
            assert!(l.texto.contains(esta), "falta «{esta}»: {}", l.texto);
        }
        let l = leer("application/json", r#"{"a":[1,2]}"#, DONDE).expect("se lee");
        assert!(l.texto.contains("\"a\""));
        assert!(leer("image/png", "x", DONDE).is_none());
    }

    #[test]
    fn una_ficha_de_internet_archive_se_lee_con_sus_archivos() {
        let donde = donde_se_lee("https://archive.org/details/metropolis?q=x").expect("es suya");
        assert_eq!(donde, "https://archive.org/metadata/metropolis");
        assert!(donde_se_lee("https://museo.example/details/x").is_none());
        let datos = r#"{"metadata":{"identifier":"metropolis","title":"Metrópolis","creator":"Fritz Lang","date":"1927","mediatype":"movies","description":"<p>Una ciudad.</p>"},
          "files":[{"name":"Metropolis 1927.mp4","size":"734003200"},{"name":"metropolis_meta.xml","size":"9"}]}"#;
        let l = leer("application/json", datos, &donde).expect("se lee");
        assert_eq!(
            (l.titulo.as_str(), l.fecha.as_deref()),
            ("Metrópolis", Some("1927"))
        );
        assert!(
            l.texto
                .contains("(https://archive.org/download/metropolis/Metropolis%201927.mp4) 735 MB"),
            "{}",
            l.texto
        );
        assert!(!l.texto.contains("_meta.xml"));
    }
}
