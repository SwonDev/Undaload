//! Del resultado al archivo: lo que dice la página de cada uno, en sus enlaces, en sus metadatos y en su reproductor, y un
//! paso más si la descarga está en otra página.

use reqwest::Url;

use super::pagina::{Marca, limpio, tras_el_cierre};
use super::plantilla::Pregunta;
use super::reconocer::{NoVale, Red};
use super::{EnSuPagina, de_fuera, el_mismo_en_varios_formatos, en_su_pagina, que_es};
use crate::texto::desescapar;
use crate::veto;

/// Enlaces de una página que se miran.
const MAX_ENLACES: usize = 4_000;

/// Lo que se baja de un resultado, desde su página.
///
/// # Errors
/// Por qué no, para la persona.
pub async fn llegar(red: &impl Red, pagina: &str, titulo: &str) -> Result<EnSuPagina, String> {
    if veto::enlace_vetado(pagina) || veto::vetado(titulo, veto::Donde::Corriente) {
        return Err(veto::NO.to_owned());
    }
    let suyo = buscar(red, pagina, titulo).await?;
    let (EnSuPagina::Iman(u) | EnSuPagina::Torrent(u) | EnSuPagina::Archivo(u)) = &suyo;
    if veto::enlace_vetado(u) {
        return Err(veto::NO.to_owned());
    }
    Ok(suyo)
}

async fn buscar(red: &impl Red, pagina: &str, titulo: &str) -> Result<EnSuPagina, String> {
    let llega = match red.pedir(Pregunta::a(pagina)).await {
        Ok(l) => l,
        // La propia dirección era el archivo.
        Err(NoVale::EsArchivo) => return Ok(EnSuPagina::Archivo(pagina.to_owned())),
        Err(no) => return Err(no.frase()),
    };
    let motivo = match en_su_pagina(&llega.respuesta, &llega.direccion, titulo) {
        Ok(suyo) => return Ok(suyo),
        Err(motivo) => motivo,
    };
    let texto = super::texto_de(&llega.respuesta);
    let Ok(direccion) = Url::parse(&llega.direccion) else {
        return Err(motivo);
    };
    let dicho = lo_que_dice(&texto, &direccion);
    let urls: Vec<&str> = dicho.archivos.iter().map(String::as_str).collect();
    if let Some(uno) = el_mismo_en_varios_formatos(&urls).or_else(|| urls.first().copied()) {
        return Ok(EnSuPagina::Archivo(uno.to_owned()));
    }
    if let Some(suyo) = super::dspace::archivo(red, &texto, &direccion).await {
        return Ok(EnSuPagina::Archivo(suyo));
    }
    // Un paso más, y ninguno después.
    let Some(otra) = dicho.descarga else {
        return Err(motivo);
    };
    match red.pedir(Pregunta::a(&otra)).await {
        Err(NoVale::EsArchivo) => Ok(EnSuPagina::Archivo(otra)),
        Ok(l) if es_un_archivo(&l.respuesta) => Ok(EnSuPagina::Archivo(otra)),
        Ok(l) => en_su_pagina(&l.respuesta, &l.direccion, titulo).map_err(|_| motivo),
        Err(_) => Err(motivo),
    }
}

/// ¿Lo que ha contestado es ya el archivo, y no una página?
fn es_un_archivo(r: &crate::net::Response) -> bool {
    let tipo = r
        .header("content-type")
        .unwrap_or_default()
        .to_ascii_lowercase();
    (200..300).contains(&r.status)
        && (de_archivo(&tipo) || r.body.starts_with(b"%PDF-") || r.body.starts_with(b"PK\x03\x04"))
}

fn de_archivo(tipo: &str) -> bool {
    let tipo = tipo.split(';').next().unwrap_or_default().trim();
    ["audio/", "video/", "application/"]
        .iter()
        .any(|t| tipo.starts_with(t))
        && !["html", "xml", "json", "javascript", "x-www-form"]
            .iter()
            .any(|no| tipo.contains(no))
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Dicho {
    archivos: Vec<String>,
    /// La página donde dice que se descarga.
    descarga: Option<String>,
}

/// Lo que dice de sí misma una página sin ponerlo en un enlace a la vista: lo que leen los buscadores académicos y los demás
/// programas (`citation_pdf_url`, Open Graph, schema.org), y lo que pone en su reproductor.
fn lo_que_dice(html: &str, direccion: &Url) -> Dicho {
    let mut dicho = Dicho::default();
    let entero = |u: &str| {
        let u = direccion.join(&desescapar(u.trim())).ok()?;
        Some(String::from(u)).filter(|u| de_fuera(u))
    };
    let (mut resto, mut mirados) = (html, 0);
    while let Some(i) = resto.find('<') {
        resto = &resto[i..];
        let Some((m, sigue)) = Marca::leer(resto) else {
            resto = &resto[1..];
            continue;
        };
        resto = sigue;
        if m.cierra {
            continue;
        }
        let bajo = |n: &str| m.valor(n).unwrap_or_default().to_ascii_lowercase();
        let suyo = match &*m.etiqueta {
            "meta" => {
                let cual = [bajo("name"), bajo("property")].concat();
                let sirve = [
                    "citation_pdf_url",
                    "citation_epub_url",
                    "og:video:secure_url",
                    "og:video",
                    "og:video:url",
                    "og:audio:secure_url",
                    "og:audio",
                    "og:audio:url",
                ]
                .contains(&&*cual);
                let de_cita = cual.starts_with("citation_");
                m.valor("content")
                    .filter(|_| sirve)
                    .and_then(|c| entero(&c))
                    .filter(|u| de_cita || que_es(u).is_some())
            }
            "link" if de_archivo(&bajo("type")) && bajo("rel").contains("alternate") => {
                m.valor("href").and_then(|h| entero(&h))
            }
            "audio" | "video" | "source" => m
                .valor("src")
                .and_then(|s| entero(&s))
                .filter(|u| que_es(u).is_some()),
            "script" => {
                if bajo("type") == "application/ld+json" {
                    let fin = resto.find("</script").unwrap_or(resto.len());
                    if let Ok(v) = serde_json::from_str(&resto[..fin]) {
                        let mut suyos = Vec::new();
                        contenidos(&v, 0, &mut suyos);
                        dicho
                            .archivos
                            .extend(suyos.iter().filter_map(|u| entero(u)));
                    }
                }
                resto = tras_el_cierre(resto, "script");
                None
            }
            "a" if dicho.descarga.is_none() && mirados < MAX_ENLACES => {
                mirados += 1;
                let fin = resto.find("</a").unwrap_or(resto.len()).min(2_000);
                let fin = (0..=fin)
                    .rev()
                    .find(|f| resto.is_char_boundary(*f))
                    .unwrap_or(0);
                let texto = sin_marcas(&resto[..fin]);
                if dice_descargar(&texto) || dice_descargar(&bajo("title")) {
                    dicho.descarga = m
                        .valor("href")
                        .filter(|h| !h.trim_start().starts_with('#'))
                        .and_then(|h| entero(&h))
                        .filter(|u| {
                            let sin_ancla = u.split('#').next().unwrap_or_default();
                            sin_ancla != direccion.as_str()
                        });
                }
                None
            }
            _ => None,
        };
        if let Some(suyo) = suyo
            && !dicho.archivos.contains(&suyo)
        {
            dicho.archivos.push(suyo);
        }
    }
    dicho
}

fn sin_marcas(html: &str) -> String {
    let mut texto = String::new();
    let mut dentro = false;
    for c in html.chars() {
        match c {
            '<' => dentro = true,
            '>' => {
                dentro = false;
                texto.push(' ');
            }
            _ if !dentro => texto.push(c),
            _ => {}
        }
    }
    limpio(&texto)
}

/// «Download», «Descargar PDF». No «Download our app» ni «Descargas».
fn dice_descargar(texto: &str) -> bool {
    const ES: [&str; 8] = [
        "download",
        "descargar",
        "descarga",
        "télécharger",
        "herunterladen",
        "scarica",
        "baixar",
        "下载",
    ];
    const NO: [&str; 7] = [
        "app", "citation", "cita", "metadata", "bibtex", "ris", "software",
    ];
    let bajo = texto.to_lowercase();
    let mut palabras = bajo
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty());
    let cuantas = palabras.clone().count();
    (1..=5).contains(&cuantas)
        && palabras.clone().any(|p| ES.contains(&p))
        && !palabras.any(|p| NO.contains(&p))
}

/// Los `contentUrl` de schema.org, estén donde estén.
fn contenidos(v: &serde_json::Value, hondo: usize, en: &mut Vec<String>) {
    if hondo > 8 || en.len() >= 50 {
        return;
    }
    match v {
        serde_json::Value::Object(o) => {
            // De una imagen, su dirección no es lo que se busca: es su portada.
            let es_imagen =
                o.get("@type").and_then(|t| t.as_str()) == Some("ImageObject") && hondo > 0;
            if let Some(u) = o
                .get("contentUrl")
                .and_then(|u| u.as_str())
                .filter(|_| !es_imagen)
            {
                en.push(u.to_owned());
            }
            o.values().for_each(|v| contenidos(v, hondo + 1, en));
        }
        serde_json::Value::Array(a) => a
            .iter()
            .take(200)
            .for_each(|v| contenidos(v, hondo + 1, en)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::super::reconocer::Llegada;
    use super::*;
    use crate::net::Response;

    struct Web(HashMap<&'static str, (&'static str, &'static str)>);

    impl Red for Web {
        async fn pedir(&self, que: Pregunta) -> Result<Llegada, NoVale> {
            let suyo = self.0.get(&*que.url);
            if suyo.is_some_and(|(t, _)| *t == "enorme") {
                return Err(NoVale::EsArchivo);
            }
            Ok(Llegada {
                direccion: que.url,
                respuesta: Response {
                    status: if suyo.is_some() { 200 } else { 404 },
                    headers: suyo
                        .map(|(t, _)| ("content-type".to_owned(), (*t).to_owned()))
                        .into_iter()
                        .collect(),
                    body: suyo.map(|(_, c)| c.as_bytes().to_vec()).unwrap_or_default(),
                },
            })
        }
    }

    fn baja(paginas: &[(&'static str, &'static str, &'static str)]) -> Result<EnSuPagina, String> {
        let web = Web(paginas.iter().map(|(u, t, c)| (*u, (*t, *c))).collect());
        tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("reloj")
            .block_on(llegar(&web, "https://a.org/f/1", "Faros"))
    }

    #[test]
    fn el_archivo_se_encuentra_en_lo_que_dice_la_pagina() {
        const HTML: &str = "text/html";
        for (pagina, archivo) in [
            (
                r#"<meta name="citation_pdf_url" content="/pdf/1">"#,
                "https://a.org/pdf/1",
            ),
            (
                r#"<meta property="og:audio" content="https://a.org/1.mp3">"#,
                "https://a.org/1.mp3",
            ),
            (
                r#"<link rel="alternate" type="application/epub+zip" href="/e/1">"#,
                "https://a.org/e/1",
            ),
            (
                r#"<video><source src="/v/1.mp4" type="video/mp4"></video>"#,
                "https://a.org/v/1.mp4",
            ),
            (
                r#"<script type="application/ld+json">{"@type":"Dataset","distribution":[{"contentUrl":"/d/1.zip"}],"image":{"@type":"ImageObject","contentUrl":"/x.jpg"}}</script>"#,
                "https://a.org/d/1.zip",
            ),
        ] {
            assert_eq!(
                baja(&[("https://a.org/f/1", HTML, pagina)]),
                Ok(EnSuPagina::Archivo(archivo.into())),
                "{pagina}"
            );
        }
    }

    #[test]
    fn de_un_repositorio_que_pinta_un_guion_se_pregunta_a_su_interfaz() {
        const JSON: &str = "application/json";
        let montones = r#"{"_embedded":{"bundles":[
            {"name":"LICENSE","_embedded":{"bitstreams":{"_embedded":{"bitstreams":[{"name":"license.txt","uuid":"33333333-3333-3333-3333-333333333333"}]}}}},
            {"name":"ORIGINAL","_embedded":{"bitstreams":{"_embedded":{"bitstreams":[
                {"name":"datos.zip","uuid":"11111111-1111-1111-1111-111111111111"},
                {"name":"Tesis de faros.pdf","uuid":"22222222-2222-2222-2222-222222222222"}]}}}}]}}"#;
        let web = |pagina| {
            let web = Web(HashMap::from([
                ("https://a.org/handle/10045/7", ("text/html", pagina)),
                (
                    "https://a.org/server/api/pid/find?id=10045/7",
                    (JSON, r#"{"uuid":"8f1c0000-0000-0000-0000-000000000001"}"#),
                ),
                (
                    "https://a.org/server/api/core/items/8f1c0000-0000-0000-0000-000000000001/bundles?size=20&embed=bitstreams",
                    (JSON, montones),
                ),
            ]));
            tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("reloj")
                .block_on(llegar(
                    &web,
                    "https://a.org/handle/10045/7",
                    "Tesis de faros",
                ))
        };
        assert_eq!(
            web("<body><ds-app></ds-app><script src=main.js></script></body>"),
            Ok(EnSuPagina::Archivo(
                "https://a.org/server/api/core/bitstreams/22222222-2222-2222-2222-222222222222/content".into()
            ))
        );
        assert!(web("<body><p>Otra cosa</p></body>").is_err());
    }

    #[test]
    fn se_da_un_paso_mas_y_solo_uno() {
        const HTML: &str = "text/html";
        let lleva = r#"<a href="/app">Download our app</a><a class=b href="/d/1"><span>Descargar</span></a>"#;
        let va = |tipo, cuerpo| {
            baja(&[
                ("https://a.org/f/1", HTML, lleva),
                ("https://a.org/d/1", tipo, cuerpo),
            ])
        };
        assert_eq!(
            va(HTML, r#"<a href="/faros.pdf">Faros</a>"#),
            Ok(EnSuPagina::Archivo("https://a.org/faros.pdf".into()))
        );
        for (tipo, cuerpo) in [
            ("application/pdf", ""),
            ("application/octet-stream", "x"),
            ("enorme", ""),
        ] {
            assert_eq!(
                va(tipo, cuerpo),
                Ok(EnSuPagina::Archivo("https://a.org/d/1".into())),
                "{tipo}"
            );
        }
        assert!(va(HTML, r#"<a href="/d/2">Download</a>"#).is_err());
        // A la red de casa no lleva ningún metadato.
        let mala = r#"<meta name="citation_pdf_url" content="https://192.168.1.1/a.pdf"><a href="http://192.168.1.1/">Download</a>"#;
        assert!(baja(&[("https://a.org/f/1", HTML, mala)]).is_err());
    }
}
