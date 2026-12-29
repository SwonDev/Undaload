//! Quién es una persona (o un canal) y qué ha sacado, según las fichas públicas: Open Library para
//! libros, `MusicBrainz` para discos, Wikidata para quien dirige, y los canales de `PeerTube` y
//! `YouTube`. Ninguna pide cuenta. Aquí van las direcciones y la lectura; la red la pone quien llama.
//!
//! Todo viene de internet: lo que no tiene identificador o nombre se descarta.

use serde_json::Value;

use crate::magnet::encode_component;
use crate::net::transport::{HttpTransport, Request};
use crate::publicacion::nombre_llano;

/// Veces que se pregunta a una ficha que dice estar ocupada.
const INTENTOS: u64 = 5;
/// Páginas de cien discos que se leen como mucho.
const PAGINAS: u64 = 8;
/// Fichas y obras que se leen como mucho de una respuesta.
const TOPE: usize = 100;
/// Bytes que se aceptan de una respuesta.
const BYTES: usize = 4 * 1024 * 1024;

/// Qué se sigue de alguien.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clase {
    /// Libros.
    Autoria,
    /// Discos.
    Artista,
    /// Películas.
    Direccion,
    /// Vídeos de un canal.
    Canal,
    /// Versiones para Mac de un juego rehecho.
    Juego,
}

/// Alguien a quien se puede seguir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ficha {
    /// Con qué se piden sus obras: «ol:OL23919A», «mb:…», «wd:Q…», «yt:UC…», «pt:canal@casa», «jr:openrct2».
    pub id: String,
    /// Qué se sigue.
    pub clase: Clase,
    /// Cómo se llama.
    pub nombre: String,
    /// Lo que lo distingue de otros con su nombre.
    pub dato: String,
    /// Cuánto se le conoce, comparable solo dentro de su clase.
    pub peso: u64,
}

/// Algo que ha sacado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Obra {
    /// Identificador estable.
    pub id: String,
    /// Título.
    pub titulo: String,
    /// «2026», «2026-03» o «2026-03-14»; vacía si no se sabe.
    pub fecha: String,
    /// Dónde verla, en los canales de vídeo.
    pub url: Option<String>,
}

fn texto<'a>(v: &'a Value, campo: &str) -> &'a str {
    v.get(campo)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
}

fn lista<'a>(v: &'a Value, campo: &str) -> impl Iterator<Item = &'a Value> {
    v.get(campo)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(TOPE)
}

fn json(cuerpo: &str) -> Result<Value, String> {
    serde_json::from_str(cuerpo).map_err(|_| "la ficha no se entiende".to_owned())
}

/// Lo que contesta `MusicBrainz`. A veces dice que está ocupado en vez de dar una lista, y eso no es que no haya nada.
fn de_musicbrainz(cuerpo: &str) -> Result<Value, String> {
    let v = json(cuerpo)?;
    if v.get("error").is_some() {
        return Err("ahora mismo no contesta".to_owned());
    }
    Ok(v)
}

/// Una cifra, venga como número o entre comillas.
fn cifra(v: &Value, campo: &str) -> u64 {
    let v = v.get(campo);
    v.and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
        .unwrap_or(0)
}

/// Solo letras y cifras ASCII, guiones y puntos: lo que puede ir en una ruta sin cambiarla.
fn seguro(trozo: &str) -> Option<&str> {
    (!trozo.is_empty()
        && trozo.len() <= 100
        && !trozo.contains("..")
        && trozo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
    .then_some(trozo)
}

fn juntar(datos: &[&str]) -> String {
    let datos: Vec<&str> = datos.iter().copied().filter(|d| !d.is_empty()).collect();
    datos.join(" · ")
}

/// Autoras y autores de Open Library.
pub fn autores(cuerpo: &str) -> Result<Vec<Ficha>, String> {
    Ok(lista(&json(cuerpo)?, "docs")
        .filter_map(|a| {
            let clave = seguro(texto(a, "key").trim_start_matches("/authors/"))?;
            let nombre = texto(a, "name");
            let obras = a.get("work_count").and_then(Value::as_u64).unwrap_or(0);
            let nacio = texto(a, "birth_date");
            let nacio = if nacio.is_empty() {
                String::new()
            } else {
                format!("nacimiento: {nacio}")
            };
            let obra = texto(a, "top_work");
            let obra = if obra.is_empty() {
                String::new()
            } else {
                format!("«{obra}»")
            };
            (!nombre.is_empty() && obras > 0).then(|| Ficha {
                id: format!("ol:{clave}"),
                clase: Clase::Autoria,
                nombre: nombre.to_owned(),
                dato: juntar(&["Libros", &nacio, &obra]),
                peso: obras,
            })
        })
        .collect())
}

/// Artistas de `MusicBrainz`.
pub fn artistas(cuerpo: &str) -> Result<Vec<Ficha>, String> {
    Ok(lista(&de_musicbrainz(cuerpo)?, "artists")
        .filter_map(|a| {
            let id = seguro(texto(a, "id"))?;
            let nombre = texto(a, "name");
            let tipo = match texto(a, "type") {
                "Group" => "grupo",
                "Orchestra" => "orquesta",
                "Choir" => "coro",
                _ => "artista",
            };
            let desde = a
                .get("life-span")
                .map(|v| texto(v, "begin"))
                .and_then(|d| d.get(..4))
                .map(|año| format!("desde {año}"))
                .unwrap_or_default();
            let zona = a.get("area").map(|v| texto(v, "name")).unwrap_or_default();
            (!nombre.is_empty()).then(|| Ficha {
                id: format!("mb:{id}"),
                clase: Clase::Artista,
                nombre: nombre.to_owned(),
                dato: juntar(&["Música", tipo, zona, &desde, texto(a, "disambiguation")]),
                peso: cifra(a, "score"),
            })
        })
        .collect())
}

/// Entradas de Wikidata que son de quien dirige o de un canal de `YouTube`, según su descripción.
pub fn entidades(cuerpo: &str) -> Result<Vec<Ficha>, String> {
    Ok(lista(&json(cuerpo)?, "search")
        .filter_map(|e| {
            let id = seguro(texto(e, "id")).filter(|i| i.starts_with('Q'))?;
            let nombre = texto(e, "label");
            let dato = texto(e, "description");
            let llano = nombre_llano(dato);
            let dice = |lista: &[&str]| llano.iter().any(|p| lista.contains(&p.as_str()));
            let clase = if dice(&["youtuber", "youtube"]) {
                Clase::Canal
            } else if dice(&["director", "directora", "cineasta", "filmmaker"]) {
                Clase::Direccion
            } else {
                return None;
            };
            (!nombre.is_empty()).then(|| Ficha {
                id: format!("wd:{id}"),
                clase,
                nombre: nombre.to_owned(),
                dato: juntar(&[
                    if clase == Clase::Canal {
                        "Canal"
                    } else {
                        "Cine"
                    },
                    dato,
                ]),
                // Wikidata ya los da de más a menos conocido.
                peso: 1,
            })
        })
        .collect())
}

/// El canal de `YouTube` que declara una de las entradas de Wikidata que vienen ahí.
pub fn canal_de_youtube(cuerpo: &str, entrada: &str) -> Option<String> {
    json(cuerpo)
        .ok()?
        .pointer(&format!(
            "/entities/{entrada}/claims/P2397/0/mainsnak/datavalue/value"
        ))
        .and_then(Value::as_str)
        .and_then(seguro)
        .map(str::to_owned)
}

/// Canales de `PeerTube`, del buscador `SepiaSearch`.
pub fn canales(cuerpo: &str) -> Result<Vec<Ficha>, String> {
    Ok(lista(&json(cuerpo)?, "data")
        .filter_map(|c| {
            let canal = seguro(texto(c, "name"))?;
            let casa = seguro(texto(c, "host")).filter(|h| h.contains('.'))?;
            let nombre = texto(c, "displayName");
            let seguidores = c.get("followersCount").and_then(Value::as_u64).unwrap_or(0);
            (!nombre.is_empty()).then(|| Ficha {
                id: format!("pt:{canal}@{casa}"),
                clase: Clase::Canal,
                nombre: nombre.to_owned(),
                dato: juntar(&[
                    "Canal de PeerTube",
                    casa,
                    &format!("{seguidores} siguiéndolo"),
                ]),
                peso: seguidores,
            })
        })
        .collect())
}

/// Libros de una autora, de Open Library.
pub fn libros(cuerpo: &str) -> Result<Vec<Obra>, String> {
    Ok(lista(&json(cuerpo)?, "docs")
        .filter_map(|l| {
            let clave = seguro(texto(l, "key").trim_start_matches("/works/"))?;
            let titulo = texto(l, "title");
            (!titulo.is_empty()).then(|| Obra {
                id: format!("ol:{clave}"),
                titulo: titulo.to_owned(),
                fecha: l
                    .get("first_publish_year")
                    .and_then(Value::as_i64)
                    .map(|a| a.to_string())
                    .unwrap_or_default(),
                url: None,
            })
        })
        .collect())
}

/// Discos y sencillos de `MusicBrainz`; sin recopilatorios, directos ni remezclas, que no son nuevos.
pub fn discos(cuerpo: &str) -> Result<Vec<Obra>, String> {
    Ok(lista(&de_musicbrainz(cuerpo)?, "release-groups")
        .filter(|d| lista(d, "secondary-types").next().is_none())
        .filter_map(|d| {
            let id = seguro(texto(d, "id"))?;
            let titulo = texto(d, "title");
            (!titulo.is_empty()).then(|| Obra {
                id: format!("mb:{id}"),
                titulo: titulo.to_owned(),
                fecha: texto(d, "first-release-date").to_owned(),
                url: None,
            })
        })
        .collect())
}

/// Cuántos discos tiene en total, para pasar de página.
fn cuantos_discos(cuerpo: &str) -> u64 {
    json(cuerpo).map_or(0, |v| cifra(&v, "release-group-count"))
}

/// De las fichas de Wikidata, las que tienen título y fecha de estreno, lo más nuevo delante. Hay una fecha por país: vale la
/// primera que hubo.
pub fn peliculas(cuerpo: &str) -> Result<Vec<Obra>, String> {
    let v = json(cuerpo)?;
    let fichas = v
        .get("entities")
        .and_then(Value::as_object)
        .ok_or("Wikidata no ha dado las fichas")?;
    let mut obras: Vec<Obra> = fichas
        .iter()
        .filter_map(|(id, ficha)| {
            let titulo = ["es", "en", "mul"]
                .iter()
                .map(|l| texto(&ficha["labels"][l], "value"))
                .find(|t| !t.is_empty())?;
            let fecha = ficha
                .pointer("/claims/P577")?
                .as_array()?
                .iter()
                .filter_map(|c| {
                    let cuando = c.pointer("/mainsnak/datavalue/value")?;
                    dia_de_wikidata(texto(cuando, "time"), cuando["precision"].as_u64()?)
                })
                .min()?;
            Some(Obra {
                id: format!("wd:{}", seguro(id)?),
                titulo: titulo.to_owned(),
                fecha,
                url: None,
            })
        })
        .collect();
    obras.sort_by(|a, b| b.fecha.cmp(&a.fecha));
    Ok(obras)
}

/// «+2026-05-02T00:00:00Z» es «2026-05-02»; si solo se sabe el año o el mes, eso.
fn dia_de_wikidata(cuando: &str, precision: u64) -> Option<String> {
    let hasta = match precision {
        11.. => 10,
        10 => 7,
        9 => 4,
        _ => return None,
    };
    let dia = cuando.strip_prefix('+')?.get(..hasta)?;
    dia.bytes()
        .all(|b| b.is_ascii_digit() || b == b'-')
        .then(|| dia.to_owned())
}

/// Las películas que dirige esa ficha, por la interfaz de Wikidata: su servicio de consultas pide que no lo usen los programas.
/// Primero, las fichas más nuevas: son las de lo que está por salir. Con sus fechas pesan, y se piden de pocas en pocas.
async fn dirigidas(red: &dyn HttpTransport, quien: &str) -> Result<Vec<Obra>, String> {
    const CUANTAS: usize = 20;
    const DE_UNA_VEZ: usize = 5;
    const WIKIDATA: &str = "https://www.wikidata.org/w/api.php?format=json&maxlag=5";
    // P57 es quien la dirige.
    let url = format!(
        "{WIKIDATA}&action=query&list=search&srlimit={CUANTAS}&srsort=create_timestamp_desc&srsearch={}",
        encode_component(&format!("haswbstatement:P57={quien}"))
    );
    let lista = json(&pedir(red, url).await?)?;
    let ids: Vec<&str> = lista
        .pointer("/query/search")
        .and_then(Value::as_array)
        .ok_or("Wikidata no ha dado la lista")?
        .iter()
        .filter_map(|r| seguro(texto(r, "title")).filter(|id| id.starts_with('Q')))
        .collect();
    let mut obras = Vec::new();
    for tanda in ids.chunks(DE_UNA_VEZ) {
        let url = format!(
            "{WIKIDATA}&action=wbgetentities&props=labels%7Cclaims&languages=es%7Cen%7Cmul&ids={}",
            tanda.join("%7C")
        );
        obras.extend(peliculas(&pedir(red, url).await?)?);
    }
    obras.sort_by(|a, b| b.fecha.cmp(&a.fecha));
    Ok(obras)
}

/// Vídeos de un canal de `PeerTube`.
pub fn videos_de_peertube(cuerpo: &str) -> Result<Vec<Obra>, String> {
    Ok(lista(&json(cuerpo)?, "data")
        .filter_map(|v| {
            let id = seguro(texto(v, "uuid"))?;
            let titulo = texto(v, "name");
            let url = texto(v, "url");
            (!titulo.is_empty() && url.starts_with("https://")).then(|| Obra {
                id: format!("pt:{id}"),
                titulo: titulo.to_owned(),
                fecha: texto(v, "publishedAt")
                    .get(..10)
                    .unwrap_or_default()
                    .to_owned(),
                url: Some(url.to_owned()),
            })
        })
        .collect())
}

/// Vídeos del canal de `YouTube`, de su RSS público.
pub fn videos_de_youtube(cuerpo: &str) -> Result<Vec<Obra>, String> {
    use quick_xml::events::Event;
    let mut lector = quick_xml::Reader::from_str(cuerpo);
    let (mut obras, mut campo) = (Vec::new(), String::new());
    let mut actual: Option<(String, String, String)> = None;
    loop {
        match lector.read_event() {
            Ok(Event::Start(e)) => {
                e.name().as_ref().clone_into(&mut campo);
                if campo == "entry" {
                    actual = Some(Default::default());
                }
            }
            Ok(Event::Text(t)) => {
                if let Some((id, titulo, fecha)) = actual.as_mut() {
                    let valor = t.xml10_content();
                    match campo.as_str() {
                        "yt:videoId" => id.push_str(&valor),
                        "title" => titulo.push_str(&valor),
                        "published" => fecha.push_str(&valor),
                        _ => {}
                    }
                }
            }
            // Las entidades («&amp;») llegan aparte del texto.
            Ok(Event::GeneralRef(r)) => {
                if let Some((_, titulo, _)) = actual.as_mut()
                    && campo == "title"
                {
                    let nombre: &str = &r;
                    if let Ok(Some(c)) = r.resolve_char_ref() {
                        titulo.push(c);
                    } else if let Some(v) = quick_xml::escape::resolve_predefined_entity(nombre) {
                        titulo.push_str(v);
                    }
                }
            }
            Ok(Event::End(e)) => {
                campo.clear();
                if e.name().as_ref() == "entry"
                    && let Some((id, titulo, fecha)) = actual.take()
                    && let Some(id) = seguro(id.trim())
                    && !titulo.trim().is_empty()
                    && obras.len() < TOPE
                {
                    obras.push(Obra {
                        id: format!("yt:{id}"),
                        titulo: titulo.trim().to_owned(),
                        fecha: fecha.get(..10).unwrap_or_default().to_owned(),
                        url: Some(format!("https://www.youtube.com/watch?v={id}")),
                    });
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Err("el canal no se entiende".to_owned()),
        }
    }
    Ok(obras)
}

/// Cómo se le pide algo a una ficha pública. Siempre igual: lo que ya ha contestado se reconoce y no se pide otra vez.
pub(crate) fn ficha_de(url: String) -> Request {
    let cabeceras = vec![
        ("User-Agent".to_owned(), crate::agente()),
        (
            "Accept".to_owned(),
            "application/json, application/atom+xml".to_owned(),
        ),
    ];
    Request::get(url, cabeceras).with_max_response_bytes(BYTES)
}

pub(crate) async fn pedir(red: &dyn HttpTransport, url: String) -> Result<String, String> {
    let mut intento = 1;
    loop {
        let respuesta = red
            .get(ficha_de(url.clone()))
            .await
            .map_err(|_| "no contesta".to_owned())?;
        if respuesta.ok() {
            return Ok(respuesta.body_text());
        }
        // `MusicBrainz` contesta 503 a ratos aunque se le pregunte despacio: se insiste un poco.
        if respuesta.status != 503 || intento == INTENTOS {
            return Err(format!("contesta {}", respuesta.status));
        }
        // Pide una por segundo: con algo más se respeta, y a ratos hacen falta tres o cuatro intentos.
        tokio::time::sleep(std::time::Duration::from_millis(1_200)).await;
        intento += 1;
    }
}

/// Dónde se buscan los autores.
pub async fn buscar_autores(red: &dyn HttpTransport, nombre: &str) -> Result<Vec<Ficha>, String> {
    let url = format!(
        "https://openlibrary.org/search/authors.json?q={}&limit=10",
        encode_component(nombre)
    );
    autores(&pedir(red, url).await?)
}

/// Los artistas.
pub async fn buscar_artistas(red: &dyn HttpTransport, nombre: &str) -> Result<Vec<Ficha>, String> {
    // Entre comillas se busca el nombre entero; las comillas de dentro sobran.
    let nombre = nombre.replace(['"', '\\'], " ");
    let url = format!(
        "https://musicbrainz.org/ws/2/artist?query={}&limit=10&fmt=json",
        encode_component(&format!("artist:\"{nombre}\""))
    );
    artistas(&pedir(red, url).await?)
}

/// Quienes dirigen y los canales de `YouTube`, con el canal ya resuelto.
pub async fn buscar_en_wikidata(
    red: &dyn HttpTransport,
    nombre: &str,
) -> Result<Vec<Ficha>, String> {
    let url = crate::idioma::busqueda_en_wikidata(nombre, "es");
    let mut fichas = entidades(&pedir(red, url).await?)?;
    let sin_canal: Vec<&str> = fichas
        .iter()
        .filter(|f| f.clase == Clase::Canal)
        .map(|f| f.id.trim_start_matches("wd:"))
        .collect();
    if sin_canal.is_empty() {
        return Ok(fichas);
    }
    // Todos de una vez: ir de uno en uno gastaba las pocas preguntas que Wikidata deja hacer.
    let url = format!(
        "https://www.wikidata.org/w/api.php?action=wbgetentities&props=claims&ids={}&format=json&maxlag=5",
        sin_canal.join("%7C")
    );
    let dicho = pedir(red, url).await.unwrap_or_default();
    fichas.retain_mut(|f| {
        if f.clase != Clase::Canal {
            return true;
        }
        let canal = canal_de_youtube(&dicho, f.id.trim_start_matches("wd:"));
        canal.map(|canal| f.id = format!("yt:{canal}")).is_some()
    });
    Ok(fichas)
}

/// Los canales de `PeerTube`.
pub async fn buscar_canales(red: &dyn HttpTransport, nombre: &str) -> Result<Vec<Ficha>, String> {
    let url = format!(
        "https://sepiasearch.org/api/v1/search/video-channels?search={}&count=10",
        encode_component(nombre)
    );
    canales(&pedir(red, url).await?)
}

/// Lo que ha sacado quien tiene ese identificador.
///
/// # Errors
/// Si la ficha no contesta o no se entiende.
pub async fn obras(red: &dyn HttpTransport, id: &str) -> Result<Vec<Obra>, String> {
    let (de, clave) = id.split_once(':').ok_or("identificador desconocido")?;
    match de {
        "ol" => {
            let clave = seguro(clave).ok_or("identificador desconocido")?;
            let url = format!(
                "https://openlibrary.org/search.json?author_key={clave}&sort=new&limit=60&fields=key,title,first_publish_year"
            );
            libros(&pedir(red, url).await?)
        }
        "mb" => {
            let clave = seguro(clave).ok_or("identificador desconocido")?;
            // La lista no viene ordenada: lo nuevo puede estar en cualquier página.
            let mut todos = Vec::new();
            for pagina in 0..PAGINAS {
                if pagina > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(1_100)).await;
                }
                let url = format!(
                    "https://musicbrainz.org/ws/2/release-group?artist={clave}&type=album|ep|single&limit=100&offset={}&fmt=json",
                    pagina * 100
                );
                let cuerpo = pedir(red, url).await?;
                todos.extend(discos(&cuerpo)?);
                if (pagina + 1) * 100 >= cuantos_discos(&cuerpo) {
                    break;
                }
            }
            Ok(todos)
        }
        "wd" => {
            let clave = seguro(clave)
                .filter(|c| c.starts_with('Q'))
                .ok_or("identificador desconocido")?;
            dirigidas(red, clave).await
        }
        "yt" => {
            let clave = seguro(clave).ok_or("identificador desconocido")?;
            let url = format!("https://www.youtube.com/feeds/videos.xml?channel_id={clave}");
            videos_de_youtube(&pedir(red, url).await?)
        }
        "pt" => {
            let (canal, casa) = clave
                .split_once('@')
                .and_then(|(c, h)| Some((seguro(c)?, seguro(h)?)))
                .ok_or("identificador desconocido")?;
            let url = format!(
                "https://{casa}/api/v1/video-channels/{canal}/videos?sort=-publishedAt&count=30"
            );
            videos_de_peertube(&pedir(red, url).await?)
        }
        _ => Err("identificador desconocido".to_owned()),
    }
}

/// De las fichas halladas, las que se llaman como lo pedido: una sola si está claro, varias si hay
/// que preguntar cuál.
#[must_use]
pub fn quienes(nombre: &str, mut fichas: Vec<Ficha>) -> Vec<Ficha> {
    let pedido = nombre_llano(nombre);
    fichas.retain(|f| nombre_llano(&f.nombre) == pedido);
    fichas.sort_by_key(|f| std::cmp::Reverse(f.peso));
    // Dentro de cada clase, quien es mucho más conocido tapa a sus homónimos.
    let mut quedan: Vec<Ficha> = Vec::new();
    for clase in [
        Clase::Autoria,
        Clase::Artista,
        Clase::Direccion,
        Clase::Canal,
    ] {
        let mut suyas = fichas.iter().filter(|f| f.clase == clase);
        let Some(primera) = suyas.next() else {
            continue;
        };
        quedan.push(primera.clone());
        let lejos = |otra: &&Ficha| match clase {
            // La puntuación de MusicBrainz va de 0 a 100.
            Clase::Artista => otra.peso + 10 < primera.peso,
            Clase::Autoria | Clase::Canal => otra.peso.saturating_mul(8) < primera.peso,
            Clase::Direccion | Clase::Juego => false,
        };
        quedan.extend(suyas.filter(|f| !lejos(f)).take(2).cloned());
    }
    // Open Library tiene a cualquiera que haya firmado un folleto: con alguien conocido de otra
    // clase, sus fichas menores no cuentan.
    if quedan.len() > 1 && quedan.iter().any(|f| f.clase != Clase::Autoria) {
        quedan.retain(|f| f.clase != Clase::Autoria || f.peso >= 5);
    }
    quedan
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_ficha_se_lee_y_lo_que_no_vale_se_descarta() {
        let autor = autores(
            r#"{"docs":[{"key":"OL31353A","name":"Ursula K. Le Guin","birth_date":"1929","top_work":"A Wizard of Earthsea","work_count":600},{"key":"../x","name":"Mala","work_count":3},{"key":"OL1A","name":"","work_count":3}]}"#,
        )
        .expect("autores");
        assert_eq!(autor.len(), 1);
        assert_eq!(autor[0].id, "ol:OL31353A");
        assert_eq!(
            autor[0].dato,
            "Libros · nacimiento: 1929 · «A Wizard of Earthsea»"
        );
        let grupo = artistas(
            r#"{"artists":[{"id":"abc-123","name":"Nirvana","type":"Group","score":100,"area":{"name":"United States"},"life-span":{"begin":"1987"},"disambiguation":"grunge"}]}"#,
        )
        .expect("artistas");
        assert_eq!(
            grupo[0].dato,
            "Música · grupo · United States · desde 1987 · grunge"
        );
        let gente = entidades(
            r#"{"search":[{"id":"Q1","label":"A","description":"directora de cine española"},{"id":"Q2","label":"B","description":"youtuber"},{"id":"Q3","label":"C","description":"municipio"}]}"#,
        )
        .expect("entidades");
        assert_eq!(
            gente.iter().map(|f| f.clase).collect::<Vec<_>>(),
            [Clase::Direccion, Clase::Canal]
        );
        assert!(autores("<html>").is_err());
    }

    /// `MusicBrainz` cambia lo que da su búsqueda el 19 de enero de 2027: quita el `target` de las relaciones y el `id` de
    /// las etiquetas, y saca las relaciones de `relation-list`. Con lo de antes y con lo de después sale lo mismo.
    #[test]
    fn musicbrainz_se_lee_igual_antes_y_despues_de_su_cambio() {
        let respuesta = |relaciones: &str, etiqueta: &str, puntos: &str| {
            format!(
                r#"{{"created":"2026-12-27T09:37:04.244Z","count":1,"offset":0,
                "artists":[{{"id":"2944824d-4c26-476f-a981-be849081942f","type":"Person","score":{puntos},"name":"Nina Simone",
                    "area":{{"id":"489ce91b","type":"Country","name":"United States"{relaciones}}},
                    "life-span":{{"begin":"1933-02-21","ended":true}},"disambiguation":null,"tags":[{etiqueta}]{relaciones}}}],
                "release-groups":[{{"id":"19ca48c1-af98-3000-bc9a-97ef5fa3e3be","score":{puntos},"count":33,
                    "title":"Little Girl Blue","first-release-date":"1958-06-24","primary-type":"Album",
                    "artist-credit":[{{"name":"Nina Simone","artist":{{"id":"2944824d","name":"Nina Simone"}}}}],
                    "tags":[{etiqueta}]{relaciones}}}]}}"#
            )
        };
        let antes = respuesta(
            r#","relation-list":[{"relations":[{"type":"part of","target":"2944824d","direction":"backward","artist":{"id":"2944824d","name":"Otra"}}]}]"#,
            r#"{"id":"12","count":3,"name":"jazz"}"#,
            "100",
        );
        let despues = respuesta(
            r#","relations":[{"type":"part of","target-type":"artist","direction":"backward","artist":{"id":"2944824d","name":"Otra"}}]"#,
            r#"{"count":3,"name":"jazz"}"#,
            "\"100\"",
        );
        let (a, b) = (
            artistas(&antes).expect("antes"),
            artistas(&despues).expect("después"),
        );
        assert_eq!(a, b);
        assert_eq!(
            (a.len(), a[0].nombre.as_str(), a[0].peso),
            (1, "Nina Simone", 100)
        );
        assert_eq!(a[0].dato, "Música · artista · United States · desde 1933");
        let (a, b) = (
            discos(&antes).expect("antes"),
            discos(&despues).expect("después"),
        );
        assert_eq!(a, b);
        assert_eq!((a.len(), a[0].titulo.as_str()), (1, "Little Girl Blue"));
    }

    #[test]
    fn musicbrainz_ocupado_no_es_que_no_haya_nada() {
        let ocupado =
            r#"{"error":"The MusicBrainz web server is currently busy. Please try again later."}"#;
        assert!(artistas(ocupado).is_err() && discos(ocupado).is_err());
    }

    #[test]
    fn las_obras_de_cada_fuente() {
        let nuevos = discos(
            r#"{"release-groups":[{"id":"r1","title":"Nuevo","first-release-date":"2026-03-01"},{"id":"r2","title":"Grandes éxitos","secondary-types":["Compilation"]}]}"#,
        )
        .expect("discos");
        assert_eq!(nuevos.len(), 1);
        assert_eq!(nuevos[0].fecha, "2026-03-01");
        let cine = peliculas(
            r#"{"entities":{
                "Q9":{"labels":{"en":{"value":"Film"},"es":{"value":"Peli"}},"claims":{"P577":[
                    {"mainsnak":{"datavalue":{"value":{"time":"+2026-06-02T00:00:00Z","precision":11}}}},
                    {"mainsnak":{"datavalue":{"value":{"time":"+2026-05-02T00:00:00Z","precision":11}}}}]}},
                "Q8":{"labels":{"en":{"value":"Soon"}},"claims":{"P577":[
                    {"mainsnak":{"datavalue":{"value":{"time":"+2027-00-00T00:00:00Z","precision":9}}}}]}},
                "Q7":{"labels":{},"claims":{"P577":[
                    {"mainsnak":{"datavalue":{"value":{"time":"+2026-01-01T00:00:00Z","precision":11}}}}]}},
                "Q6":{"labels":{"es":{"value":"Sin fecha"}},"claims":{}}}}"#,
        )
        .expect("películas");
        let cine: Vec<_> = cine
            .iter()
            .map(|o| (o.id.as_str(), o.titulo.as_str(), o.fecha.as_str()))
            .collect();
        assert_eq!(
            cine,
            [("wd:Q8", "Soon", "2027"), ("wd:Q9", "Peli", "2026-05-02")]
        );
        assert!(peliculas(r#"{"error":{"code":"maxlag"}}"#).is_err());
        let videos = videos_de_youtube(
            "<feed><title>Canal</title><entry><yt:videoId>abc_-1</yt:videoId><title>Uno &amp; dos</title><published>2026-03-14T10:00:00+00:00</published></entry></feed>",
        )
        .expect("vídeos");
        assert_eq!(videos[0].titulo, "Uno & dos");
        assert_eq!(videos[0].fecha, "2026-03-14");
    }

    #[test]
    fn solo_se_pregunta_cuando_hay_dos_que_se_llaman_igual() {
        let ficha = |id: &str, clase, peso| Ficha {
            id: id.to_owned(),
            clase,
            nombre: "Nirvana".to_owned(),
            dato: String::new(),
            peso,
        };
        let claro = quienes(
            "nirvana",
            vec![
                ficha("mb:b", Clase::Artista, 70),
                ficha("mb:a", Clase::Artista, 100),
                ficha("ol:x", Clase::Autoria, 1),
            ],
        );
        assert_eq!(claro.len(), 1);
        assert_eq!(claro[0].id, "mb:a");
        let dudoso = quienes(
            "Nirvana",
            vec![
                ficha("mb:a", Clase::Artista, 100),
                ficha("mb:b", Clase::Artista, 95),
            ],
        );
        assert_eq!(dudoso.len(), 2);
        assert!(quienes("Otra", dudoso).is_empty());
    }

    /// Los dice el servidor de otro: su dirección se abre y su identificador se guarda.
    #[test]
    fn de_peertube_solo_se_cogen_videos_por_https_y_con_identificador_llano() {
        let obras = videos_de_peertube(
            r#"{"data":[
                {"uuid":"ab-1","name":"Bueno","url":"https://a.org/w/1","publishedAt":"2026-01-02T03:04:05Z"},
                {"uuid":"ab-2","name":"Sin cifrar","url":"http://a.org/w/2","publishedAt":"2026-01-02"},
                {"uuid":"ab-3","name":"Archivo","url":"file:///etc/passwd","publishedAt":"2026-01-02"},
                {"uuid":"../4","name":"Ruta","url":"https://a.org/w/4","publishedAt":"2026-01-02"},
                {"uuid":"ab-5","name":"","url":"https://a.org/w/5","publishedAt":"2026-01-02"},
                {"uuid":"ab-6","name":"Fecha rara","url":"https://a.org/w/6","publishedAt":"ñ"}
            ]}"#,
        )
        .expect("vídeos");
        let hay: Vec<_> = obras
            .iter()
            .map(|o| (o.id.as_str(), o.url.as_deref(), o.fecha.as_str()))
            .collect();
        assert_eq!(
            hay,
            [
                ("pt:ab-1", Some("https://a.org/w/1"), "2026-01-02"),
                ("pt:ab-6", Some("https://a.org/w/6"), ""),
            ]
        );
        assert!(videos_de_peertube("<html>").is_err());
    }
}
