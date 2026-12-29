//! La ficha de una obra que ya se tiene: de qué va, quién sale, de qué género es y qué episodios tiene.
//!
//! De una serie, TVmaze sabe los episodios y sus fechas; lo demás está en Wikidata, y lo que se lee, en la
//! Wikipedia en español (CC BY-SA: se nombra y se enlaza). Solo se manda el título. El año no: sirve para elegir
//! aquí entre las que se llaman igual, y si no basta se pregunta a la persona en vez de elegir.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::enciclopedia::{self, Encontrada};
use super::para_quien::{self, Donde, Edad};
use super::{
    Lectura, Serie, TVMAZE, Tipo, WIKIDATA, año_en, buscar_lecturas, buscar_series, es_ficha, leer,
    legible, lista, serie, texto,
};
use crate::autoria;
use crate::entera::Nombres;
use crate::magnet::encode_component;
use crate::net::transport::HttpTransport;
use crate::publicacion::nombre_llano;

const WIKIPEDIA: &str = "https://es.wikipedia.org/w/api.php?format=json&maxlag=5";
/// Donde más obras de cualquier sitio tienen su artículo.
const WIKIPEDIA_INGLESA: &str = "https://en.wikipedia.org/w/api.php?format=json&maxlag=5";
/// Artículos que se dan de una descripción.
const ARTICULOS: usize = 6;
/// Quienes salen, como mucho.
const REPARTO: usize = 12;
/// Letras de la sinopsis.
const SINOPSIS: usize = 900;
/// De qué clase es en Wikidata una saga de verdad: serie cinematográfica, trilogía cinematográfica, tetralogía. «Parte de la
/// serie» se pone también a listas, como la de las cien mejores películas de la BBC, y al catálogo de un estudio.
pub(super) const SAGAS: [&str; 3] = ["Q24856", "Q13593818", "Q1443637"];
/// «Sin contenido lingüístico» y «plurilingüe» no son el idioma de una canción.
const SIN_LENGUA: [&str; 2] = ["Q22282939", "Q20923490"];
/// Sistemas y consolas que se dicen de un juego o de un programa.
const PLATAFORMAS: usize = 16;
/// Entre las que se da a elegir.
const CANDIDATAS: usize = 8;

/// De qué clase es lo que se busca.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Que {
    Serie,
    Pelicula,
}

/// De qué se busca la ficha en una lista de resultados.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cosa {
    Serie,
    Pelicula,
    Libro,
    /// Un disco o una canción.
    Disco,
    Juego,
    Programa,
}

impl From<Que> for Cosa {
    fn from(que: Que) -> Self {
        match que {
            Que::Serie => Self::Serie,
            Que::Pelicula => Self::Pelicula,
        }
    }
}

/// Una de las que se llaman así.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidata {
    /// «tvmaze:82», «wd:Q1234».
    pub id: String,
    pub nombre: String,
    /// Lo que la distingue: «película de 1984 dirigida por David Lynch».
    pub dato: String,
    pub año: Option<u16>,
}

/// Quien sale, y de qué hace si se sabe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quien {
    pub nombre: String,
    pub papel: Option<String>,
}

/// Lo que se puede saber de una obra, para decir de dónde ha salido cada cosa.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dato {
    Fecha,
    DeQueVa,
    Genero,
    Direccion,
    Reparto,
    Duracion,
    Nota,
    Episodios,
    Idioma,
    Saga,
    Autoria,
    Editor,
    Plataformas,
    Licencia,
}

/// De dónde sale un dato, para enlazarlo.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fuente {
    pub nombre: String,
    pub url: String,
    /// Lo que se ha tomado de ella. En lo que se guardó antes de apuntarlo, nada.
    #[serde(default)]
    pub que: Vec<Dato>,
    /// Cuándo se leyó. Lo pone quien la guarda; cero, si no consta.
    #[serde(default)]
    pub cuando: i64,
}

impl Fuente {
    #[must_use]
    pub fn nueva(nombre: &str, url: String, que: Vec<Dato>) -> Self {
        Self {
            nombre: nombre.to_owned(),
            url,
            que,
            cuando: 0,
        }
    }
}

/// Lo que se sabe de una obra.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Detalle {
    pub id: String,
    pub nombre: String,
    /// Cómo más se llama: con esto se junta «Money Heist» con «La casa de papel».
    pub otros: Vec<String>,
    pub año: Option<u16>,
    /// «Película de 1927 dirigida por Fritz Lang».
    pub que_es: String,
    pub sinopsis: String,
    /// De qué va, en inglés, si en español no lo cuenta nadie. No se enseña sin traducir o sin decirlo.
    pub en_ingles: String,
    pub generos: Vec<String>,
    pub direccion: Vec<String>,
    /// Quien escribe el libro, toca el disco o hace el juego o el programa.
    pub autores: Vec<String>,
    /// La editorial, el sello o quien vende el juego.
    pub publica: Vec<String>,
    /// Dónde funciona un juego o un programa: «Linux», «macOS».
    pub plataformas: Vec<String>,
    pub licencia: Option<String>,
    pub reparto: Vec<Quien>,
    /// De cero a diez.
    pub nota: Option<f32>,
    pub minutos: Option<u32>,
    pub serie: Option<Serie>,
    /// En qué idioma se hizo, en español: «japonés». De una muda, o si no consta, nada.
    pub idioma_original: Option<String>,
    /// La serie de películas de la que forma parte: «Harry Potter», «Trilogía de El Padrino». Solo si consta: que no la diga no
    /// quiere decir que no la tenga.
    pub saga: Option<String>,
    /// «tt0017136».
    pub imdb: Option<String>,
    pub fuentes: Vec<Fuente>,
    /// Con el que se estrenó o publicó en América, si no es el de España, que es `nombre`: «Intensamente».
    pub nombre_en_america: Option<String>,
    /// En chino simplificado: «头脑特工队».
    pub nombre_chino: Option<String>,
    pub nombre_ingles: Option<String>,
    /// Desde qué edad se recomienda: la de España, si consta.
    pub edad: Option<Edad>,
    /// Es pornográfica o erótica, o está clasificada X.
    pub para_adultos: bool,
    /// Alguna no ha contestado: vale para ahora, y otro día se completa.
    #[serde(skip)]
    pub a_medias: bool,
}

impl Detalle {
    /// Los datos que lleva puestos.
    #[must_use]
    pub fn puestos(&self) -> Vec<Dato> {
        let hay = [
            (Dato::Fecha, self.año.is_some()),
            (
                Dato::DeQueVa,
                !self.sinopsis.is_empty() || !self.en_ingles.is_empty(),
            ),
            (Dato::Genero, !self.generos.is_empty()),
            (Dato::Direccion, !self.direccion.is_empty()),
            (Dato::Reparto, !self.reparto.is_empty()),
            (Dato::Duracion, self.minutos.is_some()),
            (Dato::Nota, self.nota.is_some()),
            (Dato::Episodios, self.serie.is_some()),
            (Dato::Idioma, self.idioma_original.is_some()),
            (Dato::Saga, self.saga.is_some()),
            (Dato::Autoria, !self.autores.is_empty()),
            (Dato::Editor, !self.publica.is_empty()),
            (Dato::Plataformas, !self.plataformas.is_empty()),
            (Dato::Licencia, self.licencia.is_some()),
        ];
        hay.into_iter()
            .filter_map(|(d, si)| si.then_some(d))
            .collect()
    }

    /// Los que lleva y antes no estaban.
    fn puestos_desde(&self, antes: &[Dato]) -> Vec<Dato> {
        let mut nuevos = self.puestos();
        nuevos.retain(|d| !antes.contains(d));
        nuevos
    }
}

/// Lo que se ha averiguado.
#[derive(Clone, Debug, PartialEq)]
pub enum Hallada {
    Una(Box<Detalle>),
    /// Hay varias que se llaman así y nada dice cuál es.
    Varias(Vec<Candidata>),
    Ninguna,
}

/// Las que se llaman así, la que más encaja la primera.
///
/// # Errors
/// Si no contesta nadie.
pub async fn candidatas(
    red: &dyn HttpTransport,
    titulo: &str,
    que: Que,
) -> Result<Vec<Candidata>, String> {
    let nombres = Nombres::nuevos([titulo]);
    let exacta = |n: &str| nombres.es_uno(&nombre_llano(n));
    let mut hay: Vec<Candidata> = match que {
        Que::Serie => {
            let url = format!("{TVMAZE}/search/shows?q={}", encode_component(titulo));
            series_con_dato(&leer(&autoria::pedir(red, url).await?)?)
        }
        Que::Pelicula => buscar_lecturas(red, titulo)
            .await?
            .into_iter()
            .filter(|l| l.tipo == Tipo::Pelicula)
            .map(|l| Candidata {
                año: año_en(&l.dato),
                id: format!("wd:{}", l.id),
                nombre: l.nombre,
                dato: l.dato,
            })
            .collect(),
    };
    hay.sort_by_key(|c| !exacta(&c.nombre));
    hay.truncate(CANDIDATAS);
    Ok(hay)
}

fn series_con_dato(v: &Value) -> Vec<Candidata> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let s = r.get("show")?;
            let año = año_en(texto(s, "premiered"));
            let donde = ["network", "webChannel"]
                .iter()
                .find_map(|c| {
                    s.get(c)
                        .filter(|n| !n.is_null())
                        .map(|n| legible(n, "name"))
                })
                .unwrap_or_default();
            let dato = [año.map(|a| format!("serie de {a}")), Some(donde)]
                .into_iter()
                .flatten()
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            Some(Candidata {
                id: format!("tvmaze:{}", s.get("id")?.as_u64()?),
                nombre: legible(s, "name"),
                dato,
                año,
            })
        })
        .filter(|c| !c.nombre.is_empty())
        .collect()
}

/// Averigua la ficha de lo que se llama `titulo`. `año` no se manda.
///
/// # Errors
/// Si no contesta nadie: no quiere decir que no exista.
pub async fn averiguar(
    red: &dyn HttpTransport,
    titulo: &str,
    año: Option<u16>,
    que: Que,
) -> Result<Hallada, String> {
    let mut hallada = averiguar_por(red, titulo, año, que).await?;
    // Sin el año, uno de sus nombres solo podría ser el de otra.
    if año.is_some()
        && let Some(nombres) = dos_nombres(titulo)
    {
        for nombre in nombres {
            if hallada != Hallada::Ninguna {
                break;
            }
            hallada = averiguar_por(red, nombre, año, que).await?;
        }
    }
    Ok(hallada)
}

/// «Doctor Strange (Doctor Extraño)»: el que lleva y, entre paréntesis, el otro.
fn dos_nombres(titulo: &str) -> Option<[&str; 2]> {
    let (uno, otro) = titulo.trim().strip_suffix(')')?.rsplit_once('(')?;
    let nombres = [uno.trim(), otro.trim()];
    let dice = |n: &&str| n.chars().any(char::is_alphabetic);
    nombres.iter().all(dice).then_some(nombres)
}

async fn averiguar_por(
    red: &dyn HttpTransport,
    titulo: &str,
    año: Option<u16>,
    que: Que,
) -> Result<Hallada, String> {
    let titulo = titulo.trim();
    if titulo.is_empty() || titulo.split_whitespace().count() > 14 {
        return Ok(Hallada::Ninguna);
    }
    if que == Que::Pelicula {
        return de_pelicula(red, titulo, año).await;
    }
    let hay = candidatas(red, titulo, que).await?;
    match elegir(&hay, titulo, año, que) {
        Elegida::Una(id) => Ok(Hallada::Una(Box::new(por_id(red, &id, que).await?))),
        Elegida::Varias(v) => Ok(Hallada::Varias(v)),
        Elegida::Ninguna if que == Que::Serie => {
            // «Juego de tronos» se llama así en España, y su ficha no.
            let series = buscar_series(red, titulo).await?;
            let otra = super::la_serie(red, titulo, &[], series).await?;
            match otra {
                Some((s, _)) => {
                    let id = hay
                        .iter()
                        .find(|c| c.nombre == s.nombre)
                        .map(|c| c.id.clone());
                    match id {
                        Some(id) => Ok(Hallada::Una(Box::new(por_id(red, &id, que).await?))),
                        None => Ok(Hallada::Ninguna),
                    }
                }
                None => Ok(Hallada::Ninguna),
            }
        }
        Elegida::Ninguna => Ok(Hallada::Ninguna),
    }
}

/// Una película se pregunta a la vez a Wikidata y a `DBpedia`: si una calla, queda la otra. Lo de `DBpedia` solo vale si es ella
/// sin duda, y con lo que falte se vuelve a preguntar otro día.
async fn de_pelicula(
    red: &dyn HttpTransport,
    titulo: &str,
    año: Option<u16>,
) -> Result<Hallada, String> {
    let (hay, otras) = tokio::join!(
        candidatas(red, titulo, Que::Pelicula),
        enciclopedia::buscar(red, titulo)
    );
    let otras = otras.unwrap_or_default();
    let de_alli = |nombre: &str, año| enciclopedia::la_de(&otras, nombre, año, Tipo::Pelicula);
    let elegida = match hay {
        Ok(hay) => elegir(&hay, titulo, año, Que::Pelicula),
        Err(motivo) => {
            let suya = de_alli(titulo, año).ok_or(motivo)?;
            return Ok(Hallada::Una(Box::new(solo_de_alli(titulo, suya))));
        }
    };
    let id = match elegida {
        Elegida::Una(id) => id,
        Elegida::Varias(v) => return Ok(Hallada::Varias(v)),
        Elegida::Ninguna => return Ok(Hallada::Ninguna),
    };
    match por_id(red, &id, Que::Pelicula).await {
        Ok(mut d) => {
            // Las dos tienen que hablar de la misma: el año lo dice Wikidata.
            if d.año.is_some()
                && let Some(suya) = de_alli(titulo, d.año)
            {
                completar_con(&mut d, suya);
            }
            Ok(Hallada::Una(Box::new(d)))
        }
        Err(motivo) => {
            let suya = de_alli(titulo, año).ok_or(motivo)?;
            Ok(Hallada::Una(Box::new(solo_de_alli(titulo, suya))))
        }
    }
}

/// Pone lo que falta. Lo que ya se sabe no se cambia.
fn completar_con(d: &mut Detalle, suya: &Encontrada) {
    let antes = d.puestos();
    d.año = d.año.or(suya.año);
    if d.sinopsis.is_empty() && d.en_ingles.is_empty() {
        d.en_ingles.clone_from(&suya.resumen);
    }
    if d.direccion.is_empty() {
        d.direccion.clone_from(&suya.direccion);
    }
    let que = d.puestos_desde(&antes);
    if !que.is_empty() {
        d.fuentes.push(Fuente::nueva("DBpedia", suya.pagina(), que));
    }
    d.mirar_si_es_de_adultos();
}

/// Lo que se sabe si no contesta nadie más. Queda a medias.
fn solo_de_alli(titulo: &str, suya: &Encontrada) -> Detalle {
    let mut d = Detalle {
        id: format!("dbp:{}", suya.recurso),
        // Como la conoce la persona: su nombre está en inglés.
        nombre: titulo.trim().to_owned(),
        otros: vec![suya.nombre.clone()],
        a_medias: true,
        ..Detalle::default()
    };
    completar_con(&mut d, suya);
    d
}

#[derive(Debug, PartialEq)]
enum Elegida {
    Una(String),
    Varias(Vec<Candidata>),
    Ninguna,
}

/// Solo las que se llaman justo así. Con año, la de ese año, o la del de al lado: el estreno no fue el mismo día
/// en todas partes. Sin él, si hay más de una, no se elige.
fn elegir(hay: &[Candidata], titulo: &str, año: Option<u16>, que: Que) -> Elegida {
    let nombres = Nombres::nuevos([titulo]);
    let suyas: Vec<&Candidata> = hay
        .iter()
        .filter(|c| nombres.es_uno(&nombre_llano(&c.nombre)))
        .collect();
    if let Some(a) = año {
        let cerca = |margen: u16| {
            suyas
                .iter()
                .find(|c| c.año.is_some_and(|b| a.abs_diff(b) <= margen))
        };
        return match cerca(0).or_else(|| cerca(1)) {
            Some(c) => Elegida::Una(c.id.clone()),
            // Las hay, y ninguna es de ese año: no es ninguna de ellas.
            None if suyas.iter().any(|c| c.año.is_some()) => Elegida::Ninguna,
            None => suyas
                .first()
                .map_or(Elegida::Ninguna, |c| Elegida::Una(c.id.clone())),
        };
    }
    // «nosferatu.avi» puede ser la de 2024 o «Nosferatu, una sinfonía del horror»: sin año, tampoco se elige.
    let escrito = nombre_llano(titulo);
    let empiezan: Vec<&Candidata> = hay
        .iter()
        .filter(|c| nombre_llano(&c.nombre).starts_with(&escrito))
        .collect();
    let suyas = if que == Que::Pelicula && suyas.len() == 1 && empiezan.len() > 1 {
        empiezan
    } else {
        suyas
    };
    match suyas.as_slice() {
        [] => Elegida::Ninguna,
        [una] => Elegida::Una(una.id.clone()),
        varias => Elegida::Varias(varias.iter().map(|c| (*c).clone()).collect()),
    }
}

/// La ficha de una elegida.
///
/// # Errors
/// Si no contesta o no se entiende.
pub async fn por_id(red: &dyn HttpTransport, id: &str, que: Que) -> Result<Detalle, String> {
    let mut d = match id.split_once(':') {
        Some(("tvmaze", n)) if n.bytes().all(|b| b.is_ascii_digit()) => {
            en_tvmaze(red, n.parse().map_err(|_| "esa ficha no vale")?).await?
        }
        Some(("wd", q)) if es_ficha(q) => Detalle::default(),
        _ => return Err("esa ficha no vale".to_owned()),
    };
    id.clone_into(&mut d.id);
    let de_wikidata = match id.strip_prefix("wd:") {
        Some(q) => Ok(Some(q.to_owned())),
        None => en_wikidata(red, &d, que).await,
    };
    match de_wikidata {
        Ok(Some(q)) => {
            // De una serie ya se tiene lo principal; de una película es lo único.
            if let Err(e) = completar(red, &q, &mut d).await {
                if d.nombre.is_empty() {
                    return Err(e);
                }
                d.a_medias = true;
            }
        }
        Ok(None) => {}
        Err(_) => d.a_medias = true,
    }
    Ok(d)
}

/// La ficha de TVmaze con ese número.
pub(super) async fn en_tvmaze(red: &dyn HttpTransport, n: u64) -> Result<Detalle, String> {
    let url = format!("{TVMAZE}/shows/{n}?embed%5B%5D=episodes&embed%5B%5D=akas&embed%5B%5D=cast");
    de_tvmaze(&autoria::pedir(red, url).await?)
}

/// De qué va una serie que ya se conoce por su ficha, y la página de la Wikipedia que lo dice. Nada si no la tiene.
///
/// # Errors
/// Si no contesta o no se entiende.
pub async fn argumento(
    red: &dyn HttpTransport,
    nombre: &str,
    estreno: Option<u16>,
) -> Result<Option<(String, String)>, String> {
    let mut d = Detalle {
        nombre: nombre.to_owned(),
        año: estreno,
        ..Detalle::default()
    };
    let Some(q) = en_wikidata(red, &d, Que::Serie).await? else {
        return Ok(None);
    };
    completar(red, &q, &mut d).await?;
    let pagina = d.fuentes.into_iter().find(|f| f.nombre == "Wikipedia");
    match pagina {
        Some(f) if !d.sinopsis.is_empty() => Ok(Some((d.sinopsis, f.url))),
        _ if d.a_medias => Err("la Wikipedia no ha contestado".to_owned()),
        _ => Ok(None),
    }
}

/// Los títulos de los artículos de la Wikipedia que casan con una descripción, el que más primero.
///
/// # Errors
/// Si no contesta o no se entiende.
pub async fn que_obra(red: &dyn HttpTransport, descripcion: &str) -> Result<Vec<String>, String> {
    let url = format!(
        "{WIKIPEDIA_INGLESA}&action=query&list=search&srlimit={ARTICULOS}&srprop=&srsearch={}",
        encode_component(descripcion.trim())
    );
    let v = leer(&autoria::pedir(red, url).await?)?;
    Ok(v.pointer("/query/search")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|a| legible(a, "title"))
        .filter(|t| !t.is_empty())
        .take(ARTICULOS)
        .collect())
}

/// La misma serie en Wikidata: la que se llama igual y, si dice el año, es del mismo.
async fn en_wikidata(
    red: &dyn HttpTransport,
    d: &Detalle,
    que: Que,
) -> Result<Option<String>, String> {
    let tipo = match que {
        Que::Serie => Tipo::Serie,
        Que::Pelicula => Tipo::Pelicula,
    };
    let nombres = Nombres::nuevos([d.nombre.as_str()]);
    let suyas: Vec<Lectura> = buscar_lecturas(red, &d.nombre)
        .await?
        .into_iter()
        .filter(|l| l.tipo == tipo && nombres.es_uno(&nombre_llano(&l.nombre)))
        .collect();
    let del_año = suyas.iter().find(|l| {
        d.año
            .zip(año_en(&l.dato))
            .is_some_and(|(a, b)| a.abs_diff(b) <= 1)
    });
    Ok(match (del_año, suyas.as_slice()) {
        (Some(l), _) => Some(l.id.clone()),
        (None, [una]) if año_en(&una.dato).is_none() || d.año.is_none() => Some(una.id.clone()),
        _ => None,
    })
}

fn de_tvmaze(cuerpo: &str) -> Result<Detalle, String> {
    let (s, otros) = serie(cuerpo)?;
    let v = leer(cuerpo)?;
    let dentro = v.get("_embedded").cloned().unwrap_or_default();
    let reparto = lista(&dentro, "cast")
        .take(REPARTO)
        .filter_map(|c| {
            let nombre = legible(c.get("person")?, "name");
            let papel = c.get("character").map(|p| legible(p, "name"));
            (!nombre.is_empty()).then(|| Quien {
                nombre,
                papel: papel.filter(|p| !p.is_empty()),
            })
        })
        .collect();
    let imdb = v
        .pointer("/externals/imdb")
        .and_then(Value::as_str)
        .filter(|i| es_imdb(i))
        .map(str::to_owned);
    let mut d = Detalle {
        nombre: s.nombre.clone(),
        otros,
        año: s.estreno,
        que_es: s.clase.clone(),
        generos: s.generos.clone(),
        reparto,
        nota: s.nota.map(|n| f32::from(n) / 10.0),
        minutos: s.minutos,
        imdb,
        serie: Some(s.clone()),
        ..Detalle::default()
    };
    // Es uno de sus géneros, y no se enseña.
    d.para_adultos = lista(&v, "genres").any(|g| g.as_str() == Some("Adult"));
    let que = d.puestos();
    d.fuentes = vec![Fuente::nueva("TVmaze", s.url, que)];
    Ok(d)
}

fn es_imdb(id: &str) -> bool {
    id.strip_prefix("tt")
        .is_some_and(|n| (5..=10).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Los géneros de una ficha de TVmaze que se saben decir en español.
pub(super) fn generos(ficha: &Value) -> Vec<String> {
    ficha
        .get("genres")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(genero)
        .map(str::to_owned)
        .collect()
}

/// Los géneros de TVmaze, en español.
fn genero(ingles: &str) -> Option<&'static str> {
    Some(match ingles {
        "Action" => "Acción",
        "Adventure" => "Aventuras",
        "Anime" => "Anime",
        "Children" => "Infantil",
        "Comedy" => "Comedia",
        "Crime" => "Policíaca",
        "Drama" => "Drama",
        "Espionage" => "Espionaje",
        "Family" => "Familiar",
        "Fantasy" => "Fantasía",
        "Food" => "Cocina",
        "History" => "Histórica",
        "Horror" => "Terror",
        "Legal" => "Judicial",
        "Medical" => "Médica",
        "Music" => "Musical",
        "Mystery" => "Misterio",
        "Nature" => "Naturaleza",
        "Romance" => "Romántica",
        "Science-Fiction" => "Ciencia ficción",
        "Sports" => "Deportes",
        "Supernatural" => "Sobrenatural",
        "Thriller" => "Suspense",
        "Travel" => "Viajes",
        "War" => "Bélica",
        "Western" => "Wéstern",
        _ => return None,
    })
}

/// Lo que una ficha de Wikidata solo dice con números de otras fichas.
#[derive(Default)]
pub(super) struct PorNombrar {
    generos: Vec<String>,
    direccion: Vec<String>,
    reparto: Vec<String>,
    autores: Vec<String>,
    publica: Vec<String>,
    plataformas: Vec<String>,
    licencia: Vec<String>,
    idioma: Option<String>,
    /// De qué series forma parte, sin saber aún si alguna es una saga.
    pub(super) series: Vec<String>,
    /// Sus páginas en la Wikipedia, en español y en inglés.
    pub(super) pagina: Option<String>,
    pub(super) en_ingles: Option<String>,
    /// Su número en TVmaze.
    pub(super) tvmaze: Option<u64>,
    /// Qué ficha es, y lo que ya se sabía antes de leerla.
    ficha: String,
    antes: Vec<Dato>,
}

impl PorNombrar {
    /// Las fichas de las que hace falta el nombre.
    pub(super) fn ids(&self) -> impl Iterator<Item = &String> {
        [
            &self.generos,
            &self.direccion,
            &self.reparto,
            &self.autores,
            &self.publica,
            &self.plataformas,
            &self.licencia,
        ]
        .into_iter()
        .flatten()
        .chain(&self.idioma)
    }
}

/// Pone lo que Wikidata y la Wikipedia saben de `q`, sin pisar lo que ya se sabía.
async fn completar(red: &dyn HttpTransport, q: &str, d: &mut Detalle) -> Result<(), String> {
    let url = format!(
        "{WIKIDATA}&action=wbgetentities&props=labels%7Caliases%7Cdescriptions%7Cclaims%7Csitelinks&sitefilter=eswiki&languages=es%7Cen%7Cmul%7Ces-419%7Ces-mx%7Czh-cn%7Czh-hans&ids={q}"
    );
    let v = leer(&autoria::pedir(red, url).await?)?;
    let falta = leer_ficha(&v, q, Cosa::Pelicula, d)?;
    let ids: Vec<String> = falta.ids().cloned().collect();
    let (rotulos, resumen, saga) = tokio::join!(
        rotulos(red, &ids),
        async {
            match &falta.pagina {
                Some(p) => resumen(red, p).await,
                None => Ok(String::new()),
            }
        },
        la_saga(red, &falta.series)
    );
    d.a_medias = rotulos.is_err() || resumen.is_err() || saga.is_err();
    d.saga = saga.unwrap_or_default();
    nombrar(d, &falta, &rotulos.unwrap_or_default());
    con_resumen(d, &falta, resumen.unwrap_or_default());
    Ok(())
}

/// Lee la ficha `q` de una respuesta de Wikidata y dice lo que falta por nombrar.
pub(super) fn leer_ficha(
    v: &Value,
    q: &str,
    cosa: Cosa,
    d: &mut Detalle,
) -> Result<PorNombrar, String> {
    let Some(f) = v.pointer(&format!("/entities/{q}")) else {
        return Err("la ficha no está".to_owned());
    };
    let antes = d.puestos();
    let (_, nombres, dato) = super::nombres_de(v)
        .into_iter()
        .find(|(id, ..)| id == q)
        .ok_or("la ficha no está")?;
    if let Some(primero) = nombres.first() {
        if d.nombre.is_empty() {
            d.nombre.clone_from(primero);
        } else if *primero != d.nombre {
            // En español, si se llama así aquí.
            let antes = std::mem::replace(&mut d.nombre, primero.clone());
            d.otros.push(antes);
        }
    }
    d.otros.extend(nombres);
    let suyo = d.nombre.clone();
    let mut vistos = Vec::new();
    d.otros.retain(|n| {
        let nuevo = *n != suyo && !vistos.contains(n);
        vistos.push(n.clone());
        nuevo
    });
    d.otros.truncate(16);
    if !dato.is_empty() {
        d.que_es = super::con_mayuscula(&dato);
    }
    d.año = d.año.or_else(|| año_en(&dato)).or_else(|| {
        let fecha = f.pointer("/claims/P577/0/mainsnak/datavalue/value/time")?;
        año_en(fecha.as_str()?)
    });
    let (en_america, chino) = para_quien::de_otros_sitios(f);
    (d.nombre_en_america, d.nombre_chino) = (en_america, chino);
    let en_ingles = ["en", "mul"]
        .iter()
        .find_map(|l| f.pointer(&format!("/labels/{l}")));
    d.nombre_ingles = en_ingles
        .map(|l| legible(l, "value"))
        .filter(|n| !n.is_empty());
    d.edad = d.edad.take().or_else(|| para_quien::edad(f));
    d.para_adultos |= para_quien::es_de_sexo(f);
    if let Some(i) = f
        .pointer("/claims/P345/0/mainsnak/datavalue/value")
        .and_then(Value::as_str)
        .filter(|i| es_imdb(i))
    {
        d.imdb = Some(i.to_owned());
    }
    d.minutos = d.minutos.or_else(|| minutos(f));
    let pagina = |wiki: &str| {
        f.pointer(&format!("/sitelinks/{wiki}/title"))
            .and_then(Value::as_str)
            .filter(|t| t.len() <= 200 && !t.contains('|'))
            .map(str::to_owned)
    };
    let hasta = |propiedad: &str, cuantos: usize| {
        let mut suyos: Vec<String> = Vec::new();
        for id in todas(f, propiedad) {
            if suyos.len() < cuantos && !suyos.contains(&id) {
                suyos.push(id);
            }
        }
        suyos
    };
    // De un juego traducido a trece idiomas no se sabe cuál es el suyo.
    let el_unico = |propiedad: &str| {
        let suyos = mejores(f, propiedad);
        (suyos.len() == 1).then(|| suyos[0].clone())
    };
    let mut falta = PorNombrar {
        generos: hasta("P136", 5),
        series: mejores(f, "P179"),
        pagina: pagina("eswiki"),
        en_ingles: pagina("enwiki"),
        ficha: q.to_owned(),
        antes,
        ..PorNombrar::default()
    };
    match cosa {
        Cosa::Serie | Cosa::Pelicula => {
            let suyo = f.pointer("/claims/P8600/0/mainsnak/datavalue/value");
            falta.tvmaze = suyo.and_then(Value::as_str).and_then(|n| n.parse().ok());
            falta.direccion = hasta("P57", 3);
            falta.reparto = hasta("P161", REPARTO);
            // En «Juego de tronos» también se habla dothraki: el que va marcado como principal.
            falta.idioma = mejores(f, "P364").into_iter().next();
        }
        Cosa::Libro => {
            falta.autores = hasta("P50", 4);
            falta.publica = hasta("P123", 2);
            falta.idioma = el_unico("P407").or_else(|| el_unico("P364"));
        }
        Cosa::Disco => {
            falta.autores = hasta("P175", 4);
            falta.publica = hasta("P264", 2);
            falta.idioma = el_unico("P407").filter(|q| !SIN_LENGUA.contains(&q.as_str()));
        }
        Cosa::Juego => {
            falta.autores = hasta("P178", 3);
            falta.publica = hasta("P123", 3);
            falta.plataformas = hasta("P400", PLATAFORMAS);
        }
        Cosa::Programa => {
            falta.autores = hasta("P178", 3);
            falta.plataformas = hasta("P306", PLATAFORMAS);
            falta.licencia = mejores(f, "P275").into_iter().take(2).collect();
        }
    }
    Ok(falta)
}

/// Lo que dura, si dice en qué lo cuenta.
fn minutos(ficha: &Value) -> Option<u32> {
    let cantidad = ficha.pointer("/claims/P2047/0/mainsnak/datavalue/value")?;
    let n: f64 = texto(cantidad, "amount").parse().ok()?;
    let en_minutos = match texto(cantidad, "unit").rsplit('/').next()? {
        "Q7727" => n,
        "Q11574" => (n / 60.0).ceil(),
        "Q25235" => n * 60.0,
        _ => return None,
    };
    (1.0..2_000.0)
        .contains(&en_minutos)
        .then_some(en_minutos as u32)
}

/// Pone los nombres que faltaban.
pub(super) fn nombrar(d: &mut Detalle, falta: &PorNombrar, rotulos: &HashMap<String, String>) {
    let dichos = |ids: &[String]| -> Vec<String> {
        ids.iter().filter_map(|i| rotulos.get(i).cloned()).collect()
    };
    if d.generos.is_empty() {
        d.generos = dichos(&falta.generos)
            .iter()
            .map(|g| genero_claro(g))
            .collect();
        d.generos.dedup();
    }
    d.direccion = dichos(&falta.direccion);
    d.autores = dichos(&falta.autores);
    d.publica = dichos(&falta.publica);
    d.plataformas = dichos(&falta.plataformas);
    d.licencia = Some(dichos(&falta.licencia).join(", ")).filter(|l| !l.is_empty());
    d.idioma_original = falta.idioma.as_ref().and_then(|i| rotulos.get(i).cloned());
    if d.reparto.is_empty() {
        d.reparto = dichos(&falta.reparto)
            .into_iter()
            .map(|nombre| Quien {
                nombre,
                papel: None,
            })
            .collect();
    }
    let url = format!("https://www.wikidata.org/wiki/{}", falta.ficha);
    let que = d.puestos_desde(&falta.antes);
    d.fuentes.push(Fuente::nueva("Wikidata", url, que));
}

/// Pone de qué va, y la página que lo cuenta la primera.
pub(super) fn con_resumen(d: &mut Detalle, falta: &PorNombrar, resumen: String) {
    d.sinopsis = resumen;
    if let Some(p) = falta.pagina.as_deref().filter(|_| !d.sinopsis.is_empty()) {
        d.fuentes.insert(0, en_la_wikipedia("es", p));
    }
    // «Del revés», y no «Inside Out» ni «Intensamente».
    let en = |donde| para_quien::como_se_llama(&d.sinopsis, donde);
    let (aqui, alli) = (en(Donde::Espana), en(Donde::America));
    if let Some(suyo) = aqui.filter(|t| *t != d.nombre) {
        d.otros.retain(|n| *n != suyo);
        d.otros.insert(0, std::mem::replace(&mut d.nombre, suyo));
    }
    d.nombre_en_america = d.nombre_en_america.take().or(alli);
    let nombre = &d.nombre;
    d.nombre_en_america.take_if(|n| n == nombre);
    d.mirar_si_es_de_adultos();
}

pub(super) fn en_la_wikipedia(lengua: &str, pagina: &str) -> Fuente {
    let url = format!(
        "https://{lengua}.wikipedia.org/wiki/{}",
        encode_component(&pagina.replace(' ', "_"))
    );
    Fuente::nueva("Wikipedia", url, vec![Dato::DeQueVa])
}

/// «película de ciencia ficción», «cine de terror»: basta con el género.
fn genero_claro(dicho: &str) -> String {
    let llano = dicho.to_lowercase();
    let corto = [
        "película de ",
        "películas de ",
        "cine de ",
        "cine ",
        "película ",
        "serie de televisión de ",
        "serie de televisión ",
        "serie de ",
        "género ",
    ]
    .iter()
    .find_map(|p| llano.strip_prefix(p))
    .unwrap_or(&llano);
    super::con_mayuscula(corto)
}

/// Cómo se llaman en español, o en inglés si no hay otra cosa.
async fn rotulos(
    red: &dyn HttpTransport,
    ids: &[String],
) -> Result<HashMap<String, String>, String> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let url = format!(
        "{WIKIDATA}&action=wbgetentities&props=labels&languages=es%7Cen%7Cmul&ids={}",
        ids.join("%7C")
    );
    let v = leer(&autoria::pedir(red, url).await?)?;
    Ok(super::nombres_de(&v)
        .into_iter()
        .filter_map(|(id, nombres, _)| Some((id, nombres.into_iter().next()?)))
        .collect())
}

/// A qué fichas apunta esa propiedad, en su orden.
pub(super) fn todas(ficha: &Value, propiedad: &str) -> Vec<String> {
    de_rango(ficha, propiedad, |rango| rango != "deprecated")
}

/// Las marcadas como preferentes y, si no hay ninguna, las normales.
fn mejores(ficha: &Value, propiedad: &str) -> Vec<String> {
    let preferentes = de_rango(ficha, propiedad, |rango| rango == "preferred");
    if preferentes.is_empty() {
        de_rango(ficha, propiedad, |rango| rango == "normal")
    } else {
        preferentes
    }
}

fn de_rango(ficha: &Value, propiedad: &str, vale: impl Fn(&str) -> bool) -> Vec<String> {
    let suyas = ficha.pointer(&format!("/claims/{propiedad}"));
    suyas
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|c| vale(c.get("rank").and_then(Value::as_str).unwrap_or("normal")))
        .filter_map(|c| c.pointer("/mainsnak/datavalue/value/id")?.as_str())
        .filter(|id| es_ficha(id))
        .map(str::to_owned)
        .collect()
}

/// La primera de esas que es una saga de verdad. Solo pregunta si hay alguna que mirar.
async fn la_saga(red: &dyn HttpTransport, series: &[String]) -> Result<Option<String>, String> {
    /// Las que se miran: cada una es una ficha entera.
    const CABEN: usize = 3;
    let suyas = &series[..series.len().min(CABEN)];
    if suyas.is_empty() {
        return Ok(None);
    }
    let url = format!(
        "{WIKIDATA}&action=wbgetentities&props=labels%7Cclaims&languages=es%7Cen%7Cmul&ids={}",
        suyas.join("%7C")
    );
    let v = leer(&autoria::pedir(red, url).await?)?;
    let nombres = super::nombres_de(&v);
    Ok(suyas.iter().find_map(|q| {
        let f = v.pointer(&format!("/entities/{q}"))?;
        let clases = mejores(f, "P31");
        if !clases.iter().any(|c| SAGAS.contains(&c.as_str())) {
            return None;
        }
        let (_, suyos, _) = nombres.iter().find(|(id, ..)| id == q)?;
        suyos.first().cloned()
    }))
}

/// El principio de su página en la Wikipedia en español.
async fn resumen(red: &dyn HttpTransport, pagina: &str) -> Result<String, String> {
    let url = format!(
        "{WIKIPEDIA}&action=query&prop=extracts&exintro=1&explaintext=1&redirects=1&titles={}",
        encode_component(pagina)
    );
    let v = leer(&autoria::pedir(red, url).await?)?;
    let paginas = v.pointer("/query/pages").and_then(Value::as_object);
    let entero = paginas
        .and_then(|p| p.values().next())
        .map(|p| texto(p, "extract").to_owned())
        .unwrap_or_default();
    Ok(recortar(&entero))
}

/// Hasta donde cabe, acabando en una frase.
pub(super) fn recortar(entero: &str) -> String {
    let limpio: String = entero
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        // La Wikipedia deja espacios de ancho cero donde iban sus notas.
        .filter(|c| !crate::texto::cambia_el_sentido(*c) && !c.is_control() && *c != '\u{200b}')
        .take(SINOPSIS)
        .collect();
    if limpio.chars().count() < SINOPSIS {
        return limpio;
    }
    match limpio.rfind(". ") {
        Some(i) => limpio[..=i].to_owned(),
        None => format!("{limpio}…"),
    }
}

#[cfg(test)]
mod pruebas;
