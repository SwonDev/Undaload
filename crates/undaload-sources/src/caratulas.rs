//! Carátulas de fichas abiertas: de series, `TVmaze`; de películas, los carteles libres de Wikimedia
//! Commons que apunta Wikidata, y de audiolibros, Open Library. Las portadas de los juegos las da la propia
//! fuente de cada uno: aquí solo se comprueba de dónde son y se traen.
//!
//! Condiciones, miradas el 23-12-2026: `TVmaze` (CC BY-SA) deja guardar sus imágenes en el equipo de
//! quien usa la app y pide que se la nombre con un enlace; Open Library pide no recorrer su catálogo y
//! agradece el enlace, y por número de portada no tiene tope; de Commons solo se aceptan las de dominio
//! público o CC0, que no obligan a nada. Las tres se nombran, con su enlace, en Ajustes › Carátulas.
//!
//! Ante la duda, ninguna: la de otra obra es peor que un fotograma de la propia.

use serde_json::Value;

use crate::idioma::plegar_acentos;
use crate::net::{HttpTransport, Request};
use crate::publicacion::nombre_llano;

/// Lo más que ocupa una ficha y una imagen.
const MAX_FICHA: usize = 4 << 20;
const MAX_IMAGEN: usize = 6 << 20;
/// Las de Hugging Face no las hay pequeñas: son las que ha subido el autor del modelo.
const MAX_ENTERA: usize = 16 << 20;

/// De qué obra se quiere la carátula.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Buscada {
    /// Un episodio de una serie; con cualquiera de sus nombres.
    Episodio {
        /// Cómo se llama.
        nombres: Vec<String>,
        /// Temporada y número, si los tiene.
        numero: Option<(u32, u32)>,
    },
    /// Una película.
    Pelicula {
        /// Título.
        titulo: String,
        /// Año de estreno.
        año: i64,
    },
    /// Un audiolibro.
    Libro {
        /// Título.
        titulo: String,
        /// Quién lo escribió.
        autor: String,
    },
}

/// Por qué no hay carátula.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sin {
    /// No la tienen, o no es seguro que sea la suya.
    Ninguna,
    /// No se ha podido preguntar: se puede volver a intentar.
    Red,
    /// Piden que se pregunte menos.
    Espera,
}

/// Busca la carátula y devuelve la imagen tal como la da su sitio, sin abrirla.
///
/// # Errors
/// Si no la hay o no se ha podido preguntar.
pub async fn buscar(red: &dyn HttpTransport, que: &Buscada) -> Result<Vec<u8>, Sin> {
    let direccion = match que {
        Buscada::Episodio { nombres, numero } => de_serie(red, nombres, *numero).await?,
        Buscada::Pelicula { titulo, año } => de_pelicula(red, titulo, *año).await?,
        Buscada::Libro { titulo, autor } => {
            let url = format!(
                "https://openlibrary.org/search.json?title={}&author={}&limit=10&fields=title,author_name,cover_i",
                codificar(titulo),
                codificar(autor)
            );
            let portada =
                portada_de(&ficha(red, &url).await?, titulo, autor).ok_or(Sin::Ninguna)?;
            format!("https://covers.openlibrary.org/b/id/{portada}-L.jpg")
        }
    };
    traer(red, &direccion).await
}

/// Trae una imagen de una dirección [admitida](admitida), tal como la da su sitio.
///
/// # Errors
/// Si no es de un sitio conocido, no es una imagen o no se ha podido traer.
pub async fn traer(red: &dyn HttpTransport, url: &str) -> Result<Vec<u8>, Sin> {
    if !admitida(url) {
        return Err(Sin::Ninguna);
    }
    let tope = if url.starts_with(HUGGING_FACE) {
        MAX_ENTERA
    } else {
        MAX_IMAGEN
    };
    let imagen = pedir(red, url, tope).await?;
    es_imagen(&imagen).then_some(imagen).ok_or(Sin::Ninguna)
}

/// Trae la imagen de una página que ha pegado la persona, sea del sitio que sea. Que la dirección sea pública
/// lo comprueba `red`.
///
/// # Errors
/// Si la dirección no es segura, no es una imagen o no se ha podido traer.
pub async fn traer_publica(red: &dyn HttpTransport, url: &str) -> Result<Vec<u8>, Sin> {
    if !url.starts_with("https://")
        || url.len() > 2_000
        || !url.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(Sin::Ninguna);
    }
    let imagen = pedir(red, url, MAX_IMAGEN).await?;
    es_imagen(&imagen).then_some(imagen).ok_or(Sin::Ninguna)
}

/// Solo los formatos que usan estos sitios: un SVG o un PDF también se sabrían dibujar, y no hacen falta.
fn es_imagen(b: &[u8]) -> bool {
    b.starts_with(b"\x89PNG\r\n\x1a\n")
        || b.starts_with(&[0xff, 0xd8, 0xff])
        || b.starts_with(b"GIF8")
        || b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP")
}

async fn de_serie(
    red: &dyn HttpTransport,
    nombres: &[String],
    numero: Option<(u32, u32)>,
) -> Result<String, Sin> {
    let mut hallada = None;
    for nombre in nombres {
        let url = format!(
            "https://api.tvmaze.com/search/shows?q={}",
            codificar(nombre)
        );
        hallada = serie_exacta(&ficha(red, &url).await?, nombre);
        if hallada.is_some() {
            break;
        }
    }
    let (id, cartel) = hallada.ok_or(Sin::Ninguna)?;
    if let Some((temporada, episodio)) = numero {
        let url = format!(
            "https://api.tvmaze.com/shows/{id}/episodebynumber?season={temporada}&number={episodio}"
        );
        // Muchos episodios no tienen imagen, o la numeración es otra: vale la de la serie.
        if let Ok(e) = ficha(red, &url).await
            && let Some(suya) = imagen_de(&e)
        {
            return Ok(suya);
        }
    }
    cartel.ok_or(Sin::Ninguna)
}

async fn de_pelicula(red: &dyn HttpTransport, titulo: &str, año: i64) -> Result<String, Sin> {
    // P3383 es «cartel de la película», y solo apunta a archivos de Commons.
    let url = format!(
        "https://www.wikidata.org/w/api.php?action=query&list=search&format=json&srlimit=10&srsearch={}&maxlag=5",
        codificar(&format!("{titulo} haswbstatement:P3383"))
    );
    let candidatas = fichas_halladas(&ficha(red, &url).await?);
    if candidatas.is_empty() {
        return Err(Sin::Ninguna);
    }
    let url = format!(
        "https://www.wikidata.org/w/api.php?action=wbgetentities&format=json&props=labels%7Caliases%7Cclaims&ids={}&maxlag=5",
        candidatas.join("%7C")
    );
    let archivo = cartel_de(&ficha(red, &url).await?, titulo, año).ok_or(Sin::Ninguna)?;
    let url = format!(
        "https://commons.wikimedia.org/w/api.php?action=query&format=json&prop=imageinfo&iiprop=url%7Cextmetadata&iiurlwidth=640&titles={}&maxlag=5",
        codificar(&format!("File:{archivo}"))
    );
    libre(&ficha(red, &url).await?).ok_or(Sin::Ninguna)
}

async fn pedir(red: &dyn HttpTransport, url: &str, tope: usize) -> Result<Vec<u8>, Sin> {
    let cabeceras = vec![("User-Agent".to_owned(), crate::agente())];
    let peticion = Request::get(url, cabeceras).with_max_response_bytes(tope);
    let respuesta = red.get(peticion).await.map_err(|_| Sin::Red)?;
    match respuesta.status {
        200 => Ok(respuesta.body),
        429 | 503 => Err(Sin::Espera),
        400..=499 => Err(Sin::Ninguna),
        _ => Err(Sin::Red),
    }
}

async fn ficha(red: &dyn HttpTransport, url: &str) -> Result<Value, Sin> {
    let cuerpo = pedir(red, url, MAX_FICHA).await?;
    serde_json::from_slice(&cuerpo).map_err(|_| Sin::Ninguna)
}

/// Lo que puede ir en una consulta sin cambiarla.
fn codificar(texto: &str) -> String {
    let texto = texto.trim();
    crate::magnet::encode_component(&texto[..texto.floor_char_boundary(300)])
}

fn llano(nombre: &str) -> String {
    nombre_llano(&plegar_acentos(nombre)).join(" ")
}

const HUGGING_FACE: &str = "https://huggingface.co/";

/// ¿Es de un sitio conocido? Lo que diga una ficha o una fuente no lleva a otra parte.
#[must_use]
pub fn admitida(url: &str) -> bool {
    const CASAS: &[&str] = &[
        "https://image.civitai.com/",
        "https://static.tvmaze.com/",
        "https://covers.openlibrary.org/",
        "https://upload.wikimedia.org/",
        "https://thumb.wikimedia.org/",
        "https://img.itch.zone/",
        "https://cdn1.epicgames.com/",
        "https://archive.org/services/img/",
        "https://acg-media.struffelproductions.com/file/ambientCG-Web/",
        "https://cdn.polyhaven.com/asset_img/",
        "https://f-droid.org/repo/",
        "https://apt.izzysoft.de/fdroid/repo/",
        "https://freetechbooks.org/wp-content/uploads/",
        "https://assets.openstax.org/",
        "https://opengameart.org/sites/default/files/",
        "https://api.looploop.dev/cdn/asset-packs/",
        "https://images-assets.nasa.gov/",
        "https://ocw.mit.edu/courses/",
        "https://openclipart.org/image/",
        "https://images.metmuseum.org/",
        "https://3d-api.si.edu/content/",
        "https://gallica.bnf.fr/iiif/",
        "https://www.peppercarrot.com/",
        "https://raw.githubusercontent.com/",
        "https://user-images.githubusercontent.com/",
        "https://www.gutenberg.org/cache/epub/",
        "https://gitlab.com/",
        "https://cdn.modrinth.com/data/",
    ];
    // Los nombres de Commons, ya codificados, llegan a ser muy largos.
    url.len() <= 1_500
        && (CASAS.iter().any(|c| url.starts_with(c)) || de_un_repositorio(url))
        && url.bytes().all(|b| b.is_ascii_graphic())
}

/// En Hugging Face hay de todo: solo vale un archivo de un repositorio.
fn de_un_repositorio(url: &str) -> bool {
    let Some(ruta) = url.strip_prefix(HUGGING_FACE) else {
        return false;
    };
    ruta.split('/').nth(2) == Some("resolve")
        && !ruta.contains(['?', '#', '\\', '@'])
        && !ruta.split('/').any(|t| t == "..")
}

fn imagen_de(v: &Value) -> Option<String> {
    let imagen = v.get("image")?;
    ["original", "medium"]
        .iter()
        .find_map(|cual| imagen.get(cual)?.as_str())
        .map(str::to_owned)
}

/// La única serie que se llama justo así. Con dos no se sabe cuál es.
fn serie_exacta(v: &Value, nombre: &str) -> Option<(u64, Option<String>)> {
    let buscado = llano(nombre);
    let mut iguales = v
        .as_array()?
        .iter()
        .filter_map(|r| r.get("show"))
        .filter(|s| {
            s.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| llano(n) == buscado)
        });
    let una = iguales.next()?;
    if iguales.next().is_some() {
        return None;
    }
    Some((una.get("id")?.as_u64()?, imagen_de(una)))
}

fn portada_de(v: &Value, titulo: &str, autor: &str) -> Option<u64> {
    let (titulo, autor) = (llano(titulo), llano(autor));
    v.get("docs")?.as_array()?.iter().find_map(|d| {
        let suyo = llano(d.get("title")?.as_str()?) == titulo;
        let de = d
            .get("author_name")?
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .any(|a| llano(a) == autor);
        (suyo && de).then(|| d.get("cover_i")?.as_u64())?
    })
}

/// Identificadores de Wikidata: «Q» y cifras, y nada más.
fn fichas_halladas(v: &Value) -> Vec<String> {
    v.pointer("/query/search")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| r.get("title")?.as_str())
        .filter(|t| {
            t.strip_prefix('Q')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(str::to_owned)
        .collect()
}

/// El cartel de la película que se llama justo así, en cualquier idioma, y es de ese año.
fn cartel_de(v: &Value, titulo: &str, año: i64) -> Option<String> {
    let buscado = llano(titulo);
    let valores = |e: &Value, propiedad: &str| -> Vec<Value> {
        e.pointer(&format!("/claims/{propiedad}"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|c| c.pointer("/mainsnak/datavalue/value").cloned())
            .collect()
    };
    v.get("entities")?.as_object()?.values().find_map(|e| {
        let etiquetas = e.get("labels").and_then(Value::as_object);
        let otras = e.get("aliases").and_then(Value::as_object);
        let se_llama = etiquetas
            .into_iter()
            .flat_map(|l| l.values())
            .chain(
                otras
                    .into_iter()
                    .flat_map(|l| l.values().filter_map(Value::as_array).flatten()),
            )
            .filter_map(|n| n.get("value")?.as_str())
            .any(|n| llano(n) == buscado);
        let de_ese_año = valores(e, "P577").iter().any(|f| {
            f.get("time")
                .and_then(Value::as_str)
                .and_then(|t| t.get(1..5)?.parse::<i64>().ok())
                == Some(año)
        });
        (se_llama && de_ese_año)
            .then(|| valores(e, "P3383").first()?.as_str().map(str::to_owned))?
    })
}

/// La dirección de una imagen de Commons, si es de dominio público o CC0.
fn libre(v: &Value) -> Option<String> {
    let pagina = v.pointer("/query/pages")?.as_object()?.values().next()?;
    let datos = pagina.pointer("/imageinfo/0")?;
    let licencia = datos
        .pointer("/extmetadata/License/value")?
        .as_str()?
        .to_ascii_lowercase();
    let sin_condiciones = licencia == "pd" || licencia == "cc0" || licencia.starts_with("pd-");
    sin_condiciones
        .then(|| datos.get("thumburl").or_else(|| datos.get("url")))?
        .and_then(Value::as_str)
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use async_trait::async_trait;
    use serde_json::json;

    use super::*;
    use crate::net::{Response, TransportError};

    /// Contesta lo que se le diga a cada dirección y apunta lo que se le pide.
    struct Falsa(HashMap<String, (u16, Vec<u8>)>, Mutex<Vec<String>>);

    impl Falsa {
        fn con(respuestas: &[(&str, u16, Value)]) -> Self {
            let respuestas = respuestas
                .iter()
                .map(|(url, estado, v)| {
                    // Las imágenes se escriben como texto: aquí se les pone su cabecera.
                    let cuerpo = match v {
                        Value::String(que) => format!("GIF8{que}"),
                        ficha => ficha.to_string(),
                    };
                    ((*url).to_owned(), (*estado, cuerpo.into_bytes()))
                })
                .collect();
            Self(respuestas, Mutex::default())
        }
    }

    #[async_trait]
    impl HttpTransport for Falsa {
        async fn get(&self, r: Request) -> Result<Response, TransportError> {
            self.1.lock().expect("lista").push(r.url.clone());
            let (status, body) = self.0.get(&r.url).cloned().unwrap_or((404, Vec::new()));
            Ok(Response {
                status,
                headers: Vec::new(),
                body,
            })
        }
    }

    fn serie(id: u64, nombre: &str, imagen: &str) -> Value {
        json!({"score": 1.0, "show": {"id": id, "name": nombre, "image": {"original": imagen}}})
    }

    #[test]
    fn solo_se_abren_los_formatos_de_siempre() {
        assert!(es_imagen(b"\x89PNG\r\n\x1a\n...") && es_imagen(b"RIFF....WEBPVP8"));
        for malo in [&b"%PDF-1.7"[..], b"<svg", b"RIFF....WAVE", b""] {
            assert!(!es_imagen(malo));
        }
    }

    #[test]
    fn solo_valen_los_sitios_donde_guardan_sus_imagenes() {
        for bueno in [
            "https://upload.wikimedia.org/wikipedia/commons/0/0c/a.png?utm_source=x",
            "https://thumb.wikimedia.org/wikipedia/commons/thumb/7/78/a.jpg/960px-a.jpg",
            "https://static.tvmaze.com/uploads/images/a.jpg",
            "https://covers.openlibrary.org/b/id/1-L.jpg",
            "https://img.itch.zone/aW1n/315x250%23c/a.png",
            "https://image.civitai.com/x/y/width=450/1.jpeg",
            "https://huggingface.co/a/b/resolve/main/i/x.png",
        ] {
            assert!(admitida(bueno), "{bueno}");
        }
        for malo in [
            "http://upload.wikimedia.org/a.png",
            "https://upload.wikimedia.org@malo.example/a.png",
            "https://upload.wikimedia.org.malo.example/a.png",
            "https://127.0.0.1/a.png",
            "http://img.itch.zone/a.png",
            "https://img.itch.zone.example.org/a.png",
            "https://img.itch.zone/a b.png",
            "https://archive.org/details/a.png",
            "https://image.civitai.com.example.org/1.jpeg",
            "https://huggingface.co/api/whoami-v2",
            "https://huggingface.co/a/b/raw/main/x.png",
            "https://huggingface.co/a/b/resolve/../../x.png",
            "https://huggingface.co/a/b/resolve/main/x.png?token=1",
        ] {
            assert!(!admitida(malo), "{malo}");
        }
    }

    #[tokio::test]
    async fn de_un_episodio_vale_su_imagen_y_si_no_la_de_la_serie() {
        const SERIE: &str = "https://static.tvmaze.com/serie.jpg";
        const SUYA: &str = "https://static.tvmaze.com/episodio.jpg";
        let buscar_en = "https://api.tvmaze.com/search/shows?q=Pioneer%20One";
        let red = Falsa::con(&[
            (
                buscar_en,
                200,
                json!([
                    serie(1, "Pioneer Two", "x"),
                    serie(4908, "Pioneer: One", SERIE)
                ]),
            ),
            (
                "https://api.tvmaze.com/shows/4908/episodebynumber?season=1&number=2",
                200,
                json!({"image": {"original": SUYA}}),
            ),
            (SERIE, 200, json!("serie")),
            (SUYA, 200, json!("episodio")),
        ]);
        let pedir = |numero| Buscada::Episodio {
            nombres: vec!["Pioneer One".to_owned()],
            numero,
        };
        let suya = buscar(&red, &pedir(Some((1, 2)))).await;
        assert_eq!(suya.as_deref(), Ok(&b"GIF8episodio"[..]));
        let otra = buscar(&red, &pedir(Some((9, 9)))).await;
        assert_eq!(otra.as_deref(), Ok(&b"GIF8serie"[..]));
    }

    #[tokio::test]
    async fn lo_que_contesta_otra_cosa_no_es_una_portada() {
        let (buena, pagina) = ("https://img.itch.zone/a.png", "https://img.itch.zone/b.png");
        let red = Falsa::con(&[(buena, 200, json!("a")), (pagina, 200, json!({"no": 1}))]);
        assert!(traer(&red, buena).await.is_ok());
        assert_eq!(traer(&red, pagina).await, Err(Sin::Ninguna));
        let ajena = "https://img.example.org/a.png";
        assert_eq!(traer(&red, ajena).await, Err(Sin::Ninguna));
        assert_eq!(
            red.1.lock().expect("lista").len(),
            2,
            "a la ajena no se le pide"
        );
    }

    #[tokio::test]
    async fn con_dos_que_se_llaman_igual_no_se_adivina() {
        let red = Falsa::con(&[(
            "https://api.tvmaze.com/search/shows?q=The%20Office",
            200,
            json!([serie(1, "The Office", "a"), serie(2, "The Office", "b")]),
        )]);
        let que = Buscada::Episodio {
            nombres: vec!["The Office".to_owned()],
            numero: None,
        };
        assert_eq!(buscar(&red, &que).await, Err(Sin::Ninguna));
    }

    #[tokio::test]
    async fn una_ficha_no_puede_llevar_a_otro_sitio() {
        for ajena in [
            "http://static.tvmaze.com/a.jpg",
            "https://static.tvmaze.com.malo.example/a.jpg",
            "https://127.0.0.1/a.jpg",
            "file:///etc/passwd",
        ] {
            let red = Falsa::con(&[(
                "https://api.tvmaze.com/search/shows?q=Silo",
                200,
                json!([serie(1, "Silo", ajena)]),
            )]);
            let que = Buscada::Episodio {
                nombres: vec!["Silo".to_owned()],
                numero: None,
            };
            assert_eq!(buscar(&red, &que).await, Err(Sin::Ninguna), "{ajena}");
            assert_eq!(red.1.lock().expect("lista").len(), 1, "{ajena}");
        }
    }

    #[test]
    fn el_cartel_es_de_la_pelicula_de_ese_año_y_sin_condiciones() {
        let entidades = json!({"entities": {"Q1": {
            "labels": {"de": {"value": "Metropolis"}, "es": {"value": "Metrópolis"}},
            "claims": {
                "P577": [{"mainsnak": {"datavalue": {"value": {"time": "+1927-01-10T00:00:00Z"}}}}],
                "P3383": [{"mainsnak": {"datavalue": {"value": "Metropolis.jpg"}}}]
            }
        }}});
        let de = |titulo, año| cartel_de(&entidades, titulo, año);
        assert_eq!(de("Metrópolis", 1927).as_deref(), Some("Metropolis.jpg"));
        assert_eq!(de("Metropolis", 2001), None);
        assert_eq!(de("Metropolis Refound", 1927), None);

        let con = |licencia: &str| {
            json!({"query": {"pages": {"7": {"imageinfo": [{
                "thumburl": "https://upload.wikimedia.org/a.jpg",
                "extmetadata": {"License": {"value": licencia}}
            }]}}}})
        };
        assert!(libre(&con("pd")).is_some() && libre(&con("cc0")).is_some());
        assert_eq!(
            libre(&con("cc-by-sa-4.0")),
            None,
            "obliga a nombrar a su autor"
        );
        assert_eq!(libre(&json!({"query": {}})), None);
    }

    #[test]
    fn de_un_libro_tienen_que_coincidir_titulo_y_autor() {
        let v = json!({"docs": [
            {"title": "Walden Two", "author_name": ["B. F. Skinner"], "cover_i": 1},
            {"title": "Walden", "author_name": ["Henry David Thoreau"], "cover_i": 2}
        ]});
        assert_eq!(portada_de(&v, "Walden", "Henry David Thoreau"), Some(2));
        assert_eq!(portada_de(&v, "Walden", "Otra persona"), None);
    }

    #[test]
    fn lo_que_escribe_cualquiera_no_cambia_la_consulta() {
        assert_eq!(codificar(" a&b=c#d/ñ "), "a%26b%3Dc%23d%2F%C3%B1");
        let v =
            json!({"query": {"search": [{"title": "Q12"}, {"title": "Q1|x"}, {"title": "P3"}]}});
        assert_eq!(fichas_halladas(&v), ["Q12"]);
    }

    /// La dirección la ha pegado la persona o la dice una página: lo que no es una imagen por https no se pide.
    #[tokio::test]
    async fn de_una_pagina_pegada_solo_se_pide_lo_seguro() {
        let buena = "https://ejemplo.org/portada.gif";
        let mala = "https://ejemplo.org/dibujo.svg";
        let red = Falsa::con(&[(buena, 200, json!("9a")), (mala, 200, json!({"svg": 1}))]);
        let larga = format!("https://ejemplo.org/{}", "a".repeat(2_000));
        for no in [
            "http://ejemplo.org/portada.gif",
            "HTTPS://ejemplo.org/portada.gif",
            "file:///etc/passwd",
            "https://ejemplo.org/con espacio.gif",
            "https://ejemplo.org/a\r\nHost: otro",
            "https://ejemplo.org/ñ.gif",
            "",
            larga.as_str(),
        ] {
            assert!(traer_publica(&red, no).await.is_err(), "{no}");
        }
        assert!(red.1.lock().expect("lista").is_empty(), "ni se ha pedido");
        assert!(traer_publica(&red, mala).await.is_err(), "no es una imagen");
        assert!(traer_publica(&red, buena).await.is_ok());
        assert_eq!(*red.1.lock().expect("lista"), [mala, buena]);
    }
}
