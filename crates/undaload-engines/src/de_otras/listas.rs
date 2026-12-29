//! Lo que las webs y las apps dejan llevarse en un archivo: Trakt, Simkl, Letterboxd, IMDb y las listas de pódcast.
//! Puede ser de cualquiera: con topes, y lo que no se entiende se salta.

use std::collections::HashMap;
use std::io::Read as _;
use std::path::Path;

use serde_json::Value;
use undaload_sources::adaptadores::fecha;

use super::{App, DeUna, MAX_BYTES, MAXIMO, Que, Visto, apple, entero, leidos, renglon};
use crate::Result;

/// Archivos que se miran dentro de un ZIP.
const MAX_DENTRO: usize = 2_000;
/// Lo que ocupa abierto todo lo que se lee de él.
const MAX_ABIERTO: u64 = 256 << 20;
const MAX_NODOS: u32 = 200_000;

pub(super) fn leer(ruta: &Path) -> Result<DeUna> {
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    let nombre = nombre.to_lowercase();
    if nombre.ends_with(".zip") {
        return de_un_zip(ruta);
    }
    let b = entero(ruta)?;
    let texto = String::from_utf8_lossy(&b);
    let texto = texto.trim_start_matches('\u{feff}').trim_start();
    if texto.starts_with('<') {
        return opml(texto);
    }
    if texto.contains("==========") {
        return Ok(leidos::recortes(texto));
    }
    let mut hay = Vistos::default();
    hay.de_un_texto(&nombre, texto);
    hay.acabar()
}

/// Los canales de una lista de pódcast.
fn opml(texto: &str) -> Result<DeUna> {
    let opciones = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_NODOS,
        ..roxmltree::ParsingOptions::default()
    };
    let documento = roxmltree::Document::parse_with_options(texto, opciones)
        .map_err(|_| t!("no se puede leer: puede que esté a medias"))?;
    let mut suyo = DeUna::nueva(App::Opml);
    let suyos = documento
        .descendants()
        .filter(|n| n.has_tag_name("outline"));
    for uno in suyos {
        let canal = uno.attribute("xmlUrl").or_else(|| uno.attribute("xmlurl"));
        let titulo = uno.attribute("text").or_else(|| uno.attribute("title"));
        let nuevo = canal.and_then(|c| apple::programa(titulo.unwrap_or_default(), None, c, None));
        if let Some(p) = nuevo
            && !suyo.programas.iter().any(|x| x.canal == p.canal)
        {
            suyo.programas.push(p);
        }
        if suyo.programas.len() >= MAXIMO {
            break;
        }
    }
    Ok(suyo)
}

/// Lo visto, sin repetir: de cada cosa vale la última vez.
#[derive(Default)]
struct Vistos {
    app: Option<App>,
    hay: HashMap<Que, i64>,
}

impl Vistos {
    fn poner(&mut self, que: Que, cuando: i64) {
        if self.hay.len() >= MAXIMO && !self.hay.contains_key(&que) {
            return;
        }
        let suyo = self.hay.entry(que).or_insert(cuando);
        *suyo = cuando.max(*suyo);
    }

    fn acabar(self) -> Result<DeUna> {
        let app = self
            .app
            .ok_or(t!("no es de ninguna app de la que se pueda traer algo"))?;
        let mut suyo = DeUna::nueva(app);
        suyo.vistos = self
            .hay
            .into_iter()
            .map(|(que, cuando)| Visto { que, cuando })
            .collect();
        suyo.vistos.sort_by_key(|v| std::cmp::Reverse(v.cuando));
        Ok(suyo)
    }

    fn de_un_texto(&mut self, nombre: &str, texto: &str) {
        if nombre.ends_with(".json") || texto.starts_with(['[', '{']) {
            if let Ok(v) = serde_json::from_str::<Value>(texto) {
                self.de_json(&v, 2);
            }
        } else {
            self.de_csv(texto);
        }
    }

    /// Como lo escriben Trakt y Simkl, que se parecen: cada cosa con su película, o con su serie y sus temporadas.
    fn de_json(&mut self, v: &Value, quedan: u8) {
        if let Value::Object(o) = v
            && !o.contains_key("movie")
            && !o.contains_key("show")
        {
            let de_simkl = ["movies", "shows", "anime"]
                .iter()
                .any(|c| o.get(*c).is_some_and(Value::is_array));
            if de_simkl {
                self.app = Some(App::Simkl);
            }
            if quedan > 0 {
                for lista in o.values().filter(|x| x.is_array()) {
                    self.de_json(lista, quedan - 1);
                }
            }
            return;
        }
        for uno in v.as_array().into_iter().flatten() {
            self.una(uno);
        }
    }

    fn una(&mut self, v: &Value) {
        let acabada = v["status"].as_str() == Some("completed");
        if let Some((titulo, año, imdb)) = obra(&v["movie"]) {
            self.app.get_or_insert(App::Trakt);
            if let Some(cuando) = vista_el(v).or(acabada.then_some(0)) {
                self.poner(Que::Pelicula { titulo, año, imdb }, cuando);
            }
            return;
        }
        let Some((serie, _, imdb)) = obra(&v["show"]) else {
            return;
        };
        self.app.get_or_insert(App::Trakt);
        let episodio = |temporada: &Value, numero: &Value| {
            Some(Que::Episodio {
                serie: serie.clone(),
                imdb: imdb.clone(),
                temporada: u32::try_from(temporada.as_u64()?).ok()?,
                episodio: u32::try_from(numero.as_u64()?).ok()?,
            })
        };
        // Suelto, como en el historial de Trakt.
        let e = &v["episode"];
        if let (Some(que), Some(cuando)) = (episodio(&e["season"], &e["number"]), vista_el(v)) {
            self.poner(que, cuando);
        }
        for t in v["seasons"].as_array().into_iter().flatten() {
            for e in t["episodes"].as_array().into_iter().flatten() {
                // Los que solo se tienen o se quieren ver no dicen cuándo se vieron.
                if let (Some(que), Some(cuando)) =
                    (episodio(&t["number"], &e["number"]), vista_el(e))
                {
                    self.poner(que, cuando);
                }
            }
        }
    }

    /// Letterboxd e IMDb: el primer renglón dice qué es cada columna.
    fn de_csv(&mut self, texto: &str) {
        let mut filas = Csv(texto.trim_start_matches('\u{feff}'));
        let Some(cabeza) = filas.next() else { return };
        let columna = |nombre: &str| cabeza.iter().position(|c| c.trim() == nombre);
        let en = |fila: &[String], i: Option<usize>| -> String {
            i.and_then(|i| fila.get(i))
                .map(|c| renglon(c))
                .unwrap_or_default()
        };
        if columna("Letterboxd URI").is_some() {
            self.app = Some(App::Letterboxd);
            let (nombre, año) = (columna("Name"), columna("Year"));
            let dia = columna("Watched Date").or_else(|| columna("Date"));
            for fila in filas {
                let titulo = en(&fila, nombre);
                if !titulo.is_empty() {
                    let que = Que::Pelicula {
                        titulo,
                        año: en(&fila, año).parse().ok(),
                        imdb: None,
                    };
                    self.poner(que, fecha(&en(&fila, dia)).unwrap_or(0));
                }
            }
        } else if let (Some(id), Some(nota)) = (columna("Const"), columna("Your Rating")) {
            self.app = Some(App::Imdb);
            let (nombre, año) = (columna("Title"), columna("Year"));
            let (tipo, dia) = (columna("Title Type"), columna("Date Rated"));
            for fila in filas {
                let clase = en(&fila, tipo).to_lowercase().replace(' ', "");
                let titulo = en(&fila, nombre);
                // Una serie con nota no dice qué episodios se han visto.
                if titulo.is_empty()
                    || en(&fila, Some(nota)).is_empty()
                    || !matches!(clase.as_str(), "movie" | "tvmovie" | "short" | "video")
                {
                    continue;
                }
                let que = Que::Pelicula {
                    titulo,
                    año: en(&fila, año).parse().ok(),
                    imdb: es_de_imdb(&en(&fila, Some(id))),
                };
                self.poner(que, fecha(&en(&fila, dia)).unwrap_or(0));
            }
        }
    }
}

/// Cuándo consta que se vio.
fn vista_el(v: &Value) -> Option<i64> {
    ["last_watched_at", "watched_at"]
        .iter()
        .find_map(|c| v[*c].as_str().and_then(fecha))
}

/// Cómo se llama, de qué año es y qué número tiene en IMDb.
fn obra(v: &Value) -> Option<(String, Option<u16>, Option<String>)> {
    let titulo = renglon(v["title"].as_str()?);
    let año = v["year"].as_u64().and_then(|a| u16::try_from(a).ok());
    let imdb = v["ids"]["imdb"].as_str().and_then(es_de_imdb);
    (!titulo.is_empty()).then_some((titulo, año, imdb))
}

fn es_de_imdb(id: &str) -> Option<String> {
    let cifras = id.strip_prefix("tt")?;
    let vale = (5..=10).contains(&cifras.len()) && cifras.bytes().all(|b| b.is_ascii_digit());
    vale.then(|| id.to_owned())
}

/// Las filas de un CSV: entre comillas cabe todo, también un salto de línea.
struct Csv<'a>(&'a str);

impl Iterator for Csv<'_> {
    type Item = Vec<String>;

    fn next(&mut self) -> Option<Vec<String>> {
        if self.0.is_empty() {
            return None;
        }
        let mut fila = vec![String::new()];
        let mut entre_comillas = false;
        let mut letras = self.0.char_indices().peekable();
        while let Some((i, c)) = letras.next() {
            let ultima = fila.last_mut()?;
            match c {
                '"' if entre_comillas && letras.next_if(|(_, x)| *x == '"').is_some() => {
                    ultima.push('"');
                }
                '"' => entre_comillas = !entre_comillas,
                ',' if !entre_comillas => fila.push(String::new()),
                '\n' if !entre_comillas => {
                    self.0 = &self.0[i + 1..];
                    return Some(fila);
                }
                '\r' if !entre_comillas => {}
                _ => ultima.push(c),
            }
        }
        self.0 = "";
        Some(fila)
    }
}

/// Lo que Trakt, Simkl y Letterboxd dan junto. De Letterboxd, lo borrado va aparte y no cuenta.
fn de_un_zip(ruta: &Path) -> Result<DeUna> {
    let mut dentro = zip::ZipArchive::new(std::fs::File::open(ruta)?)?;
    let mut hay = Vistos::default();
    let mut queda = MAX_ABIERTO;
    for i in 0..dentro.len().min(MAX_DENTRO) {
        let Ok(uno) = dentro.by_index(i) else {
            continue;
        };
        let Ok(nombre) = uno.name().map(|n| n.to_lowercase()) else {
            continue;
        };
        let util = nombre.ends_with(".json") || nombre.ends_with(".csv");
        let aparte = ["deleted/", "orphaned/", "__macosx/"]
            .iter()
            .any(|a| nombre.contains(a));
        // «Quiero ver» y las listas de Letterboxd se escriben igual que lo visto.
        let solo_apuntadas = nombre.ends_with(".csv")
            && (nombre.contains("watchlist")
                || nombre.contains("lists/")
                || nombre.contains("likes/"));
        if !util || aparte || solo_apuntadas || !uno.is_file() {
            continue;
        }
        let mut b = Vec::new();
        let tope = MAX_BYTES.min(queda);
        // Lo que mide abierto lo dice el propio ZIP, y puede mentir.
        if uno.take(tope + 1).read_to_end(&mut b).is_err() {
            continue;
        }
        let mide = b.len() as u64;
        if mide > tope {
            return Err(t!("es demasiado grande").into());
        }
        queda -= mide;
        hay.de_un_texto(&nombre, &String::from_utf8_lossy(&b));
    }
    hay.acabar()
}
