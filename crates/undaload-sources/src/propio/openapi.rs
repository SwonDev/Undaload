//! Las interfaces que publica una web para los programas, contadas en OpenAPI (o Swagger, que es como se llamaba antes): de
//! ahí sale dónde se busca. Muchas cierran su portada a los programas y dan esto al lado, que es por donde los quieren.
//!
//! Solo se leen las direcciones y cómo se llama lo que se escribe. Lo demás del documento no se mira.

use reqwest::Url;
use serde_json::Value;

use super::plantilla::Plantilla;
use crate::texto::desescapar;

/// Cómo se llama lo que se escribe, lo más claro delante.
const SE_ESCRIBE: [&str; 9] = [
    "q",
    "query",
    "search",
    "searchterm",
    "search_query",
    "term",
    "keyword",
    "keywords",
    "text",
];
const MAX_VIAS: usize = 3;
const MAX_RENGLONES: usize = 60_000;

/// ¿Es el propio documento, y no la página que lo enseña?
pub(super) fn lo_es(texto: &str) -> bool {
    let inicio = texto.trim_start_matches('\u{feff}').trim_start();
    let inicio = inicio.get(..400).unwrap_or(inicio);
    ["openapi:", "swagger:"]
        .iter()
        .any(|p| inicio.starts_with(p))
        || inicio.starts_with('{')
            && (inicio.contains("\"openapi\"") || inicio.contains("\"swagger\""))
}

/// Dónde está el documento, en la página que lo enseña: Redoc, Swagger UI y las demás lo dicen de una de estas maneras.
pub(super) fn donde_esta(html: &str, direccion: &Url) -> Vec<String> {
    let mut hay: Vec<String> = Vec::new();
    let mut poner = |dicho: &str| {
        let dicho = desescapar(dicho.trim());
        if let Ok(u) = direccion.join(&dicho)
            && es_suya(&u, direccion)
            && hay.len() < MAX_VIAS
            && !hay.contains(&u.to_string())
        {
            hay.push(u.into());
        }
    };
    /// Lo que va entre comillas justo detrás.
    fn entre_comillas(resto: &str) -> Option<&str> {
        let resto = resto.trim_start();
        let comilla = resto.chars().next().filter(|c| ['"', '\''].contains(c))?;
        let fin = resto[1..].find(comilla).filter(|f| *f < 300)?;
        Some(&resto[1..=fin])
    }
    for marca in ["spec-url=", "data-url=", "Redoc.init(", "url:", "\"url\":"] {
        for (i, _) in html.match_indices(marca).take(20) {
            let dicho = entre_comillas(&html[i + marca.len()..]);
            // «url:» lo dicen muchas cosas: la suya acaba como un documento.
            let suya =
                |u: &&str| !marca.contains("url:") && !marca.contains("\"url\"") || parece(u);
            if let Some(dicho) = dicho.filter(suya) {
                poner(dicho);
            }
        }
    }
    for (i, _) in html.match_indices("href=").take(4_000) {
        if let Some(dicho) = entre_comillas(&html[i + 5..]).filter(|u| parece(u)) {
            poner(dicho);
        }
    }
    hay
}

fn es_suya(u: &Url, direccion: &Url) -> bool {
    let servidores = u.host_str().zip(direccion.host_str());
    u.scheme() == "https" && servidores.is_some_and(|(a, b)| super::vias::mismo_sitio(a, b))
}

fn parece(url: &str) -> bool {
    let bajo = url.to_ascii_lowercase();
    let ruta = bajo.split(['?', '#']).next().unwrap_or_default();
    let acaba = [".json", ".yml", ".yaml"].iter().any(|e| ruta.ends_with(e));
    acaba
        && ["openapi", "swagger", "api-docs", "apidocs"]
            .iter()
            .any(|p| ruta.contains(p))
}

/// Una ruta a la que se pregunta y cómo se llama lo que se escribe en ella.
type Ruta = (String, Vec<String>);

/// Las maneras de buscar que cuenta el documento, la que más lo parece delante.
pub(super) fn vias(texto: &str, direccion: &Url) -> Vec<Plantilla> {
    let (base, rutas) = serde_json::from_str::<Value>(texto.trim_start_matches('\u{feff}'))
        .map_or_else(|_| de_yaml(texto), |v| de_json(&v));
    let base = match base {
        Some(b) => direccion.join(&format!("{}/", b.trim_end_matches('/'))),
        None => direccion.join("/"),
    };
    // Los documentos dicen también servidores de pruebas y de otros: solo se pregunta en esta web.
    let Some(base) = base.ok().filter(|b| es_suya(b, direccion)) else {
        return Vec::new();
    };
    let mut hay: Vec<(usize, usize, Plantilla)> = Vec::new();
    for (ruta, escriben) in rutas {
        // Con un hueco en la ruta es la ficha de uno, no una búsqueda.
        let puesto = SE_ESCRIBE
            .iter()
            .position(|n| escriben.iter().any(|e| e.eq_ignore_ascii_case(n)));
        let Some(puesto) = puesto.filter(|_| !ruta.contains('{')) else {
            continue;
        };
        let nombre = escriben
            .iter()
            .find(|e| e.eq_ignore_ascii_case(SE_ESCRIBE[puesto]));
        let Some((nombre, entera)) = nombre.zip(base.join(ruta.trim_start_matches('/')).ok())
        else {
            continue;
        };
        let Ok(via) = Plantilla::nueva(&format!("{entera}?{nombre}={{palabras+}}")) else {
            continue;
        };
        let busca = ruta.to_ascii_lowercase().contains("search");
        hay.push((usize::from(!busca), puesto, via));
    }
    // Las que se dicen igual, en el orden en que las cuenta.
    hay.sort_by_key(|(busca, puesto, _)| (*busca, *puesto));
    hay.into_iter().map(|(.., v)| v).take(MAX_VIAS).collect()
}

fn de_json(v: &Value) -> (Option<String>, Vec<Ruta>) {
    let base = v
        .pointer("/servers/0/url")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            // En Swagger 2, por partes.
            let ruta = v.get("basePath").and_then(Value::as_str).unwrap_or("/");
            Some(match v.get("host").and_then(Value::as_str) {
                Some(host) => format!("https://{host}{ruta}"),
                None => ruta.to_owned(),
            })
        });
    let nombre = |p: &Value| -> Option<String> {
        // Lo que se repite en varias se cuenta aparte.
        let suyo = p
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|r| v.pointer(r.strip_prefix('#')?))
            .unwrap_or(p);
        (suyo.get("in")?.as_str()? == "query").then_some(())?;
        Some(suyo.get("name")?.as_str()?.to_owned())
    };
    let rutas = v
        .get("paths")
        .and_then(Value::as_object)
        .into_iter()
        .flatten();
    let rutas = rutas.take(2_000).filter_map(|(ruta, que)| {
        let get = que.get("get")?;
        let suyos = [que.get("parameters"), get.get("parameters")];
        let suyos = suyos
            .into_iter()
            .flatten()
            .filter_map(Value::as_array)
            .flatten();
        Some((ruta.clone(), suyos.filter_map(nombre).collect()))
    });
    (base, rutas.collect())
}

/// Lo mismo en YAML, sin leerlo entero: por renglones y por lo que entran. Basta para esto, y no hace falta otra librería.
fn de_yaml(texto: &str) -> (Option<String>, Vec<Ruta>) {
    fn limpio(t: &str) -> String {
        t.trim().trim_matches(['\'', '"']).to_owned()
    }
    let (mut base, mut rutas): (Option<String>, Vec<Ruta>) = (None, Vec::new());
    let (mut parte, mut entra_ruta, mut en_get) = (String::new(), None, false);
    // El parámetro que se está leyendo: cómo se llama y si va en la consulta.
    let (mut nombre, mut en_consulta): (Option<String>, bool) = (None, false);
    for renglon in texto.lines().take(MAX_RENGLONES) {
        let dentro = renglon.trim_start();
        if dentro.is_empty() || dentro.starts_with('#') {
            continue;
        }
        let entra = renglon.len() - dentro.len();
        if entra == 0 && !dentro.starts_with('-') {
            parte = dentro.split(':').next().unwrap_or_default().to_owned();
            (en_get, nombre, en_consulta) = (false, None, false);
            continue;
        }
        let (uno_nuevo, dato) = dentro
            .strip_prefix("- ")
            .map_or((false, dentro), |d| (true, d.trim_start()));
        let Some((clave, valor)) = dato.split_once(':') else {
            continue;
        };
        if parte == "servers" && clave == "url" && base.is_none() {
            base = Some(limpio(valor));
        }
        if parte != "paths" {
            continue;
        }
        let clave = limpio(clave);
        if clave.starts_with('/') && entra_ruta.is_none_or(|e| entra <= e) {
            entra_ruta = Some(entra);
            rutas.push((clave, Vec::new()));
            (en_get, nombre, en_consulta) = (false, None, false);
            continue;
        }
        if ["get", "post", "put", "patch", "delete", "head", "options"].contains(&&*clave)
            && valor.trim().is_empty()
        {
            (en_get, nombre, en_consulta) = (clave == "get", None, false);
            continue;
        }
        if uno_nuevo {
            (nombre, en_consulta) = (None, false);
        }
        match &*clave {
            "name" if nombre.is_none() => nombre = Some(limpio(valor)),
            "in" => en_consulta = limpio(valor) == "query",
            "$ref" if valor.contains("/parameters/") => {
                // Contado aparte: se suele llamar como lo que es.
                nombre = valor.rsplit('/').next().map(limpio);
                en_consulta = true;
            }
            _ => {}
        }
        if en_get
            && en_consulta
            && let Some(suyo) = nombre.take_if(|_| true)
            && let Some((_, escriben)) = rutas.last_mut()
        {
            escriben.push(suyo);
            en_consulta = false;
        }
    }
    (base, rutas)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn textos(doc: &str, donde: &str) -> Vec<String> {
        let vias = vias(doc, &Url::parse(donde).expect("dirección"));
        vias.iter().map(|v| v.texto().to_owned()).collect()
    }

    #[test]
    fn de_un_yaml_sale_donde_se_busca() {
        let doc = "openapi: 3.0.0\nservers:\n  - url: https://a.org/api/v2\n    description: name\n  - url: https://pruebas.a.org/\npaths:\n  /faros:\n    get:\n      parameters:\n        - in: query\n          name: page\n    post:\n      parameters:\n        - in: query\n          name: q\n  /search:\n    get:\n      summary: Buscar\n      parameters:\n        - in: query\n          name: q\n          schema:\n            type: string\n        - name: autor\n          in: query\n  /faros/{id}:\n    get:\n      parameters:\n        - in: query\n          name: q\ncomponents:\n  parameters:\n    x:\n      name: q\n      in: query\n";
        assert!(lo_es(doc));
        assert_eq!(
            textos(doc, "https://a.org/openapi.yml"),
            ["https://a.org/api/v2/search?q={palabras+}"]
        );
        // Sin decir en qué servidor, el suyo; y con el nombre delante también vale.
        let doc = "openapi: 3.0.3\npaths:\n  /v1/images/:\n    get:\n      parameters:\n      - name: q\n        in: query\n      - $ref: '#/components/parameters/page'\n";
        assert_eq!(
            textos(doc, "https://api.a.org/v1/schema/"),
            ["https://api.a.org/v1/images/?q={palabras+}"]
        );
    }

    #[test]
    fn y_de_un_json_nuevo_o_de_antes() {
        let nuevo = r##"{"openapi":"3.1.0","servers":[{"url":"/api"}],"paths":{"/obras":{"parameters":[{"$ref":"#/components/parameters/busca"}],"get":{}}},
            "components":{"parameters":{"busca":{"name":"query","in":"query"}}}}"##;
        assert_eq!(
            textos(nuevo, "https://a.org/openapi.json"),
            ["https://a.org/api/obras?query={palabras+}"]
        );
        let de_antes = r#"{"swagger":"2.0","host":"api.a.org","basePath":"/v1","paths":{"/buscar":{"get":{"parameters":[{"name":"term","in":"query"}]}},"/x":{"get":{"parameters":[{"name":"q","in":"header"}]}}}}"#;
        assert_eq!(
            textos(de_antes, "https://a.org/swagger.json"),
            ["https://api.a.org/v1/buscar?term={palabras+}"]
        );
        assert!(
            textos("{}", "https://a.org/").is_empty()
                && textos("hola: mundo", "https://a.org/").is_empty()
        );
    }

    #[test]
    fn se_sabe_donde_esta_el_documento() {
        let donde =
            |html: &str| donde_esta(html, &Url::parse("https://a.org/v1/").expect("dirección"));
        for (html, esta) in [
            (
                "<openapi-explorer spec-url=\"/openapi.yml\">",
                "https://a.org/openapi.yml",
            ),
            (
                "<script>Redoc.init(\"/v1/schema/\", a)</script>",
                "https://a.org/v1/schema/",
            ),
            (
                "<script>SwaggerUIBundle({ url: '../swagger/v1/swagger.json' })</script>",
                "https://a.org/swagger/v1/swagger.json",
            ),
            (
                "<a href='openapi.json'>Spec</a>",
                "https://a.org/v1/openapi.json",
            ),
        ] {
            assert_eq!(donde(html), [esta], "{html}");
        }
        assert!(
            donde("<script>var a = { url: '/foto.png' }</script><a href=/api>API</a>").is_empty()
        );
    }
}
