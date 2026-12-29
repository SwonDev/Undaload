//! Pódcast: lo que dice el canal de un programa y sus episodios, y los programas que encuentra Apple por su nombre.
//! Aquí solo se lee; pedirlo es de quien lo usa.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::adaptadores::fecha;
use crate::adaptadores::rss::{attr, attrs, lower};
use crate::net::client::es_url_http;

/// Episodios que se guardan de un programa, los últimos: los de algunos se cuentan por miles.
const MAX_EPISODIOS: usize = 3_000;
/// Los que se leen antes de quedarse con esos. Hay canales que empiezan por el primero.
const MAX_LEIDOS: usize = 30_000;
const MAX_TITULO: usize = 300;
const MAX_TEXTO: usize = 4_000;
/// Programas que se piden al buscar por el nombre.
const HALLADOS: usize = 25;

/// Capítulos que se leen de un episodio.
const MAX_CAPITULOS: usize = 1_000;

/// Lo que se dice de un canal sin episodios.
pub const VACIO: &str = "ese canal no tiene nada que oír";

/// Un programa.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Programa {
    pub titulo: String,
    pub autor: Option<String>,
    pub descripcion: String,
    pub imagen: Option<String>,
    /// Lo último, delante.
    pub episodios: Vec<Episodio>,
    /// El canal se ha mudado aquí.
    pub nueva: Option<String>,
    /// Ha llegado cortado o mal escrito: puede faltar algo.
    pub cortado: bool,
}

impl Programa {
    /// Con qué se reconoce cada episodio aunque cambie de dirección: lo que dice su canal que es suyo y, si no lo dice o
    /// lo repite en varios, su dirección sin lo que va detrás del `?`.
    #[must_use]
    pub fn senas(&self) -> Vec<String> {
        let mut veces: HashMap<&str, usize> = HashMap::new();
        for e in &self.episodios {
            *veces.entry(e.guid.as_deref().unwrap_or("")).or_default() += 1;
        }
        let suya = |e: &Episodio| {
            let guid = e.guid.as_deref().filter(|g| veces.get(g) == Some(&1));
            let sin_mas = || e.url.split(['?', '#']).next().unwrap_or(&e.url);
            guid.unwrap_or_else(sin_mas).to_owned()
        };
        self.episodios.iter().map(suya).collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Episodio {
    pub titulo: String,
    /// Dónde está su sonido.
    pub url: String,
    /// Lo que su canal dice que lo distingue de los demás.
    pub guid: Option<String>,
    /// Dónde están sus capítulos, si no van en el sonido.
    pub capitulos: Option<String>,
    pub tamano: Option<u64>,
    /// Segundos desde 1970.
    pub publicado: Option<i64>,
    /// En segundos.
    pub duracion: Option<u32>,
}

/// Un programa encontrado por su nombre.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hallado {
    pub titulo: String,
    pub autor: Option<String>,
    pub imagen: Option<String>,
    /// La dirección de su canal.
    pub canal: String,
}

/// Lo que se va sabiendo de un episodio.
#[derive(Default)]
struct Suelto {
    episodio: Episodio,
    es_sonido: bool,
}

/// Lee el canal de un programa. Perdona lo que esté mal escrito, y se queda con lo que se entienda.
///
/// # Errors
/// Si no es un canal, o no tiene nada que oír.
pub fn leer(texto: &str) -> Result<Programa, &'static str> {
    const NO: &str = "eso no es un pódcast";
    let mut lector = Reader::from_str(texto.trim_start_matches('\u{feff}').trim_start());
    let ajustes = lector.config_mut();
    ajustes.check_end_names = false;
    ajustes.allow_unmatched_ends = true;
    let mut programa = Programa::default();
    let mut suyo: Option<Suelto> = None;
    let mut dentro: Vec<String> = Vec::new();
    let mut dicho = String::new();
    let mut es_canal = false;
    loop {
        let Ok(suceso) = lector.read_event() else {
            programa.cortado = true;
            break;
        };
        match suceso {
            Event::Start(e) => {
                let nombre = lower(e.local_name().as_ref());
                if dentro.len() >= 64 {
                    break;
                }
                es_canal |= matches!(nombre.as_str(), "rss" | "channel" | "rdf");
                if nombre == "item" {
                    suyo = Some(Suelto::default());
                }
                con_atributos(&mut programa, suyo.as_mut(), &nombre, &e);
                dentro.push(nombre);
                dicho.clear();
            }
            Event::Empty(e) => {
                let nombre = lower(e.local_name().as_ref());
                con_atributos(&mut programa, suyo.as_mut(), &nombre, &e);
            }
            Event::Text(t) if dicho.len() < MAX_TEXTO => dicho.push_str(&t.xml10_content()),
            Event::CData(t) if dicho.len() < MAX_TEXTO => dicho.push_str(&t),
            Event::GeneralRef(r) if dicho.len() < MAX_TEXTO => {
                let nombre: &str = &r;
                match r.resolve_char_ref() {
                    Ok(Some(c)) => dicho.push(c),
                    _ => dicho.push_str(
                        quick_xml::escape::resolve_predefined_entity(nombre).unwrap_or(" "),
                    ),
                }
            }
            Event::End(e) => {
                let nombre = lower(e.local_name().as_ref());
                let Some(i) = dentro.iter().rposition(|n| *n == nombre) else {
                    continue;
                };
                dentro.truncate(i);
                let valor = std::mem::take(&mut dicho);
                let padre = dentro.last().map(String::as_str);
                if nombre == "item" {
                    if let Some(s) = suyo.take().filter(|s| s.es_sonido)
                        && programa.episodios.len() < MAX_LEIDOS
                    {
                        programa.episodios.push(s.episodio);
                    }
                } else if let Some(s) = suyo.as_mut().filter(|_| padre == Some("item")) {
                    del_episodio(&mut s.episodio, &nombre, &valor);
                } else if suyo.is_none() {
                    del_programa(&mut programa, &nombre, padre, &valor);
                }
            }
            Event::Eof => {
                programa.cortado = dentro.iter().any(|n| n == "channel");
                break;
            }
            _ => {}
        }
    }
    if !es_canal {
        return Err(NO);
    }
    // Al mudarse, muchos dejan el viejo sin episodios.
    if programa.episodios.is_empty() && programa.nueva.is_none() {
        return Err(VACIO);
    }
    for e in &mut programa.episodios {
        if e.titulo.is_empty() {
            e.titulo.clone_from(&programa.titulo);
        }
    }
    ordenar(&mut programa.episodios);
    let mut vistos = HashSet::new();
    programa
        .episodios
        .retain(|e| vistos.insert((e.guid.clone(), e.url.clone())));
    programa.episodios.truncate(MAX_EPISODIOS);
    Ok(programa)
}

/// Lo último, delante. Uno sin fecha, o con una que no existe, se queda al lado del que tenía al lado.
fn ordenar(episodios: &mut [Episodio]) {
    let Some(primera) = episodios.iter().find_map(|e| e.publicado) else {
        return;
    };
    let mut va = primera;
    let mut con_fecha: Vec<(i64, Episodio)> = Vec::with_capacity(episodios.len());
    for e in episodios.iter_mut() {
        va = e.publicado.unwrap_or(va);
        con_fecha.push((va, std::mem::take(e)));
    }
    con_fecha.sort_by_key(|(cuando, _)| std::cmp::Reverse(*cuando));
    for (sitio, (_, e)) in episodios.iter_mut().zip(con_fecha) {
        *sitio = e;
    }
}

/// El texto de un canal, en las letras que dice que usa: aún los hay que no son UTF-8.
#[must_use]
pub fn texto(bytes: &[u8]) -> Cow<'_, str> {
    if let Ok(t) = std::str::from_utf8(bytes) {
        return Cow::Borrowed(t);
    }
    let cabeza = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]);
    let dice = cabeza
        .split_once("encoding=")
        .and_then(|(_, r)| r.trim_start_matches(['"', '\'']).split(['"', '\'']).next())
        .and_then(|n| encoding_rs::Encoding::for_label(n.as_bytes()));
    dice.unwrap_or(encoding_rs::UTF_8).decode(bytes).0
}

/// Los capítulos de un episodio, en su archivo aparte: el segundo en el que empieza cada uno y su nombre.
#[must_use]
pub fn capitulos(json: &[u8]) -> Vec<(f64, Option<String>)> {
    let leido: serde_json::Value = serde_json::from_slice(json).unwrap_or_default();
    let lista = leido.get("chapters").and_then(|c| c.as_array());
    let uno = |c: &serde_json::Value| {
        // Los que solo cambian la imagen no son para la lista.
        if c.get("toc").and_then(serde_json::Value::as_bool) == Some(false) {
            return None;
        }
        let desde = c.get("startTime")?.as_f64()?;
        let titulo = c.get("title").and_then(|t| t.as_str());
        let titulo = titulo.map(|t| llano(t, MAX_TITULO));
        (desde.is_finite() && desde >= 0.0).then(|| (desde, titulo.filter(|t| !t.is_empty())))
    };
    let todos = lista.into_iter().flatten().take(MAX_CAPITULOS);
    let mut hay: Vec<_> = todos.filter_map(uno).collect();
    hay.sort_by(|a, b| a.0.total_cmp(&b.0));
    hay.dedup_by(|b, a| b.0 - a.0 < 0.01);
    hay
}

fn con_atributos(p: &mut Programa, suyo: Option<&mut Suelto>, nombre: &str, e: &BytesStart) {
    match (nombre, suyo) {
        ("chapters", Some(s)) if s.episodio.capitulos.is_none() => {
            let a = attrs(e);
            let url = attr(&a, "url").filter(|u| es_url_http(u));
            s.episodio.capitulos = url.map(ToOwned::to_owned);
        }
        ("enclosure", Some(s)) if !s.es_sonido => {
            let a = attrs(e);
            let Some(url) = attr(&a, "url").filter(|u| es_url_http(u)) else {
                return;
            };
            let tipo = attr(&a, "type").unwrap_or_default().to_ascii_lowercase();
            let ruta = url
                .split(['?', '#'])
                .next()
                .unwrap_or(url)
                .to_ascii_lowercase();
            // Los hay en vídeo, y con un PDF al lado.
            s.es_sonido = tipo.starts_with("audio/")
                || [".mp3", ".m4a", ".aac", ".ogg", ".opus"]
                    .iter()
                    .any(|x| ruta.ends_with(x));
            if s.es_sonido {
                url.clone_into(&mut s.episodio.url);
                let mide = attr(&a, "length").and_then(|l| l.parse().ok());
                // Muchos ponen un cero, o lo que dura.
                s.episodio.tamano = mide.filter(|m| *m > 100_000);
            }
        }
        // La de iTunes va en un atributo; la de siempre, en su `url`.
        ("image", None) if p.imagen.is_none() => {
            p.imagen = attr(&attrs(e), "href")
                .filter(|u| es_url_http(u))
                .map(str::to_owned);
        }
        _ => {}
    }
}

fn del_episodio(e: &mut Episodio, nombre: &str, valor: &str) {
    match nombre {
        "title" if e.titulo.is_empty() => e.titulo = llano(valor, MAX_TITULO),
        "guid" if e.guid.is_none() => {
            e.guid = Some(llano(valor, MAX_TITULO)).filter(|g| !g.is_empty());
        }
        "pubdate" => e.publicado = fecha(valor),
        "duration" => e.duracion = duracion(valor),
        _ => {}
    }
}

fn del_programa(p: &mut Programa, nombre: &str, padre: Option<&str>, valor: &str) {
    match (nombre, padre) {
        ("title", Some("channel")) if p.titulo.is_empty() => p.titulo = llano(valor, MAX_TITULO),
        ("author", Some("channel")) => {
            p.autor = Some(llano(valor, MAX_TITULO)).filter(|a| !a.is_empty());
        }
        ("description" | "summary", Some("channel")) if p.descripcion.is_empty() => {
            p.descripcion = llano(valor, MAX_TEXTO);
        }
        ("new-feed-url", Some("channel")) => {
            p.nueva = Some(valor.trim().to_owned()).filter(|u| es_url_http(u));
        }
        ("url", Some("image")) if p.imagen.is_none() => {
            p.imagen = Some(valor.trim().to_owned()).filter(|u| es_url_http(u));
        }
        _ => {}
    }
}

/// `1:02:03`, `62:03` o los segundos.
fn duracion(texto: &str) -> Option<u32> {
    let mut total = 0_u32;
    for parte in texto.trim().split(':') {
        let n: f64 = parte.trim().parse().ok()?;
        total = total
            .checked_mul(60)?
            .checked_add(n.clamp(0.0, 1e6) as u32)?;
    }
    (total > 0).then_some(total)
}

/// Sin etiquetas, sin signos invisibles y con los espacios juntos.
fn llano(texto: &str, maximo: usize) -> String {
    let mut sale = String::new();
    let mut en_etiqueta = false;
    for c in texto.chars() {
        match c {
            '<' => en_etiqueta = true,
            '>' if en_etiqueta => {
                en_etiqueta = false;
                sale.push(' ');
            }
            _ if en_etiqueta => {}
            c if c.is_control() => sale.push(' '),
            c => sale.push(c),
        }
    }
    let junto = sale.split_whitespace().collect::<Vec<_>>().join(" ");
    junto.chars().take(maximo).collect()
}

/// Dónde se pregunta a Apple por un nombre.
#[must_use]
pub fn direccion_de_buscar(nombre: &str) -> String {
    let nombre = crate::magnet::encode_component(nombre.trim());
    format!("https://itunes.apple.com/search?media=podcast&limit={HALLADOS}&term={nombre}")
}

/// Los programas de lo que contesta Apple.
///
/// # Errors
/// Si no se entiende.
pub fn hallados(json: &[u8]) -> Result<Vec<Hallado>, serde_json::Error> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Uno {
        collection_name: Option<String>,
        artist_name: Option<String>,
        artwork_url600: Option<String>,
        feed_url: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Todos {
        results: Vec<Uno>,
    }
    let todos: Todos = serde_json::from_slice(json)?;
    let vale = |u: &String| es_url_http(u);
    let uno = |u: Uno| {
        Some(Hallado {
            titulo: llano(&u.collection_name?, MAX_TITULO),
            autor: u.artist_name.map(|a| llano(&a, MAX_TITULO)),
            imagen: u.artwork_url600.filter(vale),
            canal: u.feed_url.filter(vale)?,
        })
    };
    Ok(todos.results.into_iter().filter_map(uno).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANAL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><channel>
<title>Mareas &amp; faros</title><itunes:author>Radio Marejada</itunes:author>
<description><![CDATA[<p>Historias de la <b>costa</b>.</p>]]></description>
<itunes:image href="https://p.example/tapa.jpg"/>
<image><url>https://p.example/pequena.png</url><title>Otro título</title></image>
<item><title>El primero</title><pubDate>Tue, 12 Mar 2024 10:30:00 +0000</pubDate>
<enclosure url="https://p.example/1.mp3?a=1&amp;b=2" length="5000000" type="audio/mpeg"/>
<itunes:duration>1:02:03</itunes:duration></item>
<item><title>El segundo</title><pubDate>Tue, 19 Mar 2024 10:30:00 +0000</pubDate>
<enclosure url="https://p.example/2.m4a" length="0" type=""/><itunes:duration>125</itunes:duration></item>
<item><title>Solo un texto</title><pubDate>Tue, 19 Mar 2024 10:30:00 +0000</pubDate></item>
<item><title>En vídeo</title><enclosure url="https://p.example/3.mp4" type="video/mp4"/></item>
<item><title>Malo</title><enclosure url="file:///etc/passwd" type="audio/mpeg"/></item>
</channel></rss>"#;

    #[test]
    fn de_un_canal_salen_sus_episodios_con_lo_ultimo_delante() {
        let p = leer(CANAL).expect("lo es");
        assert_eq!(p.titulo, "Mareas & faros");
        assert_eq!(p.autor.as_deref(), Some("Radio Marejada"));
        assert_eq!(p.descripcion, "Historias de la costa .");
        assert_eq!(p.imagen.as_deref(), Some("https://p.example/tapa.jpg"));
        let titulos: Vec<_> = p.episodios.iter().map(|e| e.titulo.as_str()).collect();
        assert_eq!(titulos, ["El segundo", "El primero"]);
        let (segundo, primero) = (&p.episodios[0], &p.episodios[1]);
        assert_eq!(primero.url, "https://p.example/1.mp3?a=1&b=2");
        assert_eq!(
            (primero.duracion, primero.tamano),
            (Some(3_723), Some(5_000_000))
        );
        assert_eq!((segundo.duracion, segundo.tamano), (Some(125), None));
    }

    fn canal(dentro: &str) -> String {
        format!("<rss><channel><title>Mareas</title>{dentro}</channel></rss>")
    }

    fn uno(guid: &str, url: &str, fecha: &str) -> String {
        format!(
            "<item><title>{url}</title><guid>{guid}</guid><pubDate>{fecha}</pubDate>\
             <enclosure url=\"https://p.example/{url}\" type=\"audio/mpeg\"/></item>"
        )
    }

    fn urls(p: &Programa) -> Vec<&str> {
        let todos = p.episodios.iter();
        todos.filter_map(|e| e.url.rsplit('/').next()).collect()
    }

    /// Una fecha imposible dejaba sin ordenar todo el canal, y lo último pasaba a ser lo primero que se publicó.
    #[test]
    fn una_fecha_mala_no_desordena_las_demas() {
        let c = canal(
            &[
                uno("a", "1.mp3", "Tue, 05 Mar 2024 10:00:00 GMT"),
                uno("b", "2.mp3", "Tue, 35 Mar 2024 10:00:00 GMT"),
                uno("c", "3.mp3", "Tue, 19 Mar 2024 10:00:00 GMT"),
            ]
            .concat(),
        );
        let p = leer(&c).expect("lo es");
        assert_eq!(urls(&p), ["3.mp3", "1.mp3", "2.mp3"]);
        assert_eq!(p.episodios[2].publicado, None, "no se inventa ninguna");
    }

    #[test]
    fn el_repetido_sale_una_vez_y_los_parecidos_todos() {
        let fecha = "Tue, 05 Mar 2024 10:00:00 GMT";
        let repetido = uno("a", "1.mp3", fecha).repeat(2);
        // Hay canales que ponen lo mismo en todos: no por eso son el mismo.
        let iguales: String = (0..24)
            .map(|h| uno("https://p.example", &format!("h{h}.mp3"), fecha))
            .collect();
        let p = leer(&canal(&(repetido + &iguales))).expect("lo es");
        assert_eq!(p.episodios.len(), 25);
        let senas = p.senas();
        assert_eq!(senas[0], "a");
        assert_eq!(senas[1], "https://p.example/h0.mp3");
        assert_eq!(senas.iter().collect::<HashSet<_>>().len(), 25);
    }

    /// De un canal que empieza por el primero se guardaban los más viejos.
    #[test]
    fn de_los_que_no_caben_se_quedan_los_ultimos() {
        let dia = |n: usize| format!("{:04}-01-01T00:00:00Z", 1000 + n);
        let todos: String = (0..MAX_EPISODIOS + 5)
            .map(|n| uno(&n.to_string(), &format!("{n}.mp3"), &dia(n)))
            .collect();
        let p = leer(&canal(&todos)).expect("lo es");
        assert_eq!(p.episodios.len(), MAX_EPISODIOS);
        assert_eq!(urls(&p)[0], format!("{}.mp3", MAX_EPISODIOS + 4));
    }

    #[test]
    fn se_sabe_si_se_ha_mudado_y_si_ha_llegado_entero() {
        let nueva = "<itunes:new-feed-url>https://n.example/c</itunes:new-feed-url>";
        let p = leer(&canal(nueva)).expect("mudado, aunque vacío");
        assert_eq!(p.nueva.as_deref(), Some("https://n.example/c"));
        assert!(!p.cortado && p.episodios.is_empty());
        let malo = "<itunes:new-feed-url>file:///etc/passwd</itunes:new-feed-url>";
        assert!(leer(&canal(malo)).is_err());
        let entero = canal(&uno("a", "1.mp3", "").repeat(2));
        assert!(!leer(&entero).expect("lo es").cortado);
        let corte = entero.rfind("<item>").expect("está") + 9;
        assert!(leer(&entero[..corte]).expect("lo es").cortado);
    }

    #[test]
    fn los_capitulos_de_un_archivo_aparte_se_leen_en_orden() {
        let suyo = uno("a", "1.mp3", "").replace(
            "</item>",
            "<podcast:chapters url=\"https://p.example/1.json\" type=\"application/json+chapters\"/>\
             <podcast:value type=\"lightning\"/><podcast:nuevo>x</podcast:nuevo></item>",
        );
        let p = leer(&canal(&suyo)).expect("lo es");
        let donde = p.episodios[0].capitulos.as_deref();
        assert_eq!(donde, Some("https://p.example/1.json"));
        let json = br#"{"version":"1.2.0","chapters":[
            {"startTime":30,"title":"La marea"},{"startTime":0},{"startTime":30.001,"title":"Otra"},
            {"startTime":40,"title":"Foto","toc":false},{"startTime":-1},{"title":"Sin sitio"}]}"#;
        let hay = [(0.0, None), (30.0, Some("La marea".to_owned()))];
        assert_eq!(capitulos(json), hay);
        assert!(capitulos(b"[]").is_empty() && capitulos(b"{").is_empty());
    }

    #[test]
    fn se_lee_con_las_letras_que_dice() {
        let xml = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><rss>Ma\xf1ana</rss>";
        assert!(texto(xml).contains("Mañana"));
        assert!(matches!(
            texto("Mañana".as_bytes()),
            Cow::Borrowed("Mañana")
        ));
    }

    #[test]
    fn lo_que_no_es_un_podcast_se_dice() {
        assert!(leer("<html><body>Hola</body></html>").is_err());
        assert!(leer("no es nada").is_err());
        assert!(leer("<rss><channel><title>Blog</title></channel></rss>").is_err());
        // Cortado a medias, vale lo que haya llegado.
        let corte = CANAL.find("<item><title>El segundo").expect("está");
        assert_eq!(leer(&CANAL[..corte]).expect("lo es").episodios.len(), 1);
    }

    #[test]
    fn de_apple_solo_los_que_dicen_su_canal() {
        let json = br#"{"resultCount":2,"results":[
            {"collectionName":"Mareas","artistName":"Ana","artworkUrl600":"https://a.example/x.jpg","feedUrl":"https://p.example/c"},
            {"collectionName":"Sin canal"},{"collectionName":"Raro","feedUrl":"javascript:alert(1)"}]}"#;
        let hay = hallados(json).expect("se entiende");
        assert_eq!(hay.len(), 1);
        assert_eq!(
            (hay[0].titulo.as_str(), hay[0].canal.as_str()),
            ("Mareas", "https://p.example/c")
        );
        assert!(
            direccion_de_buscar("mar y sal & más").contains("term=mar%20y%20sal%20%26%20m%C3%A1s")
        );
    }
}
