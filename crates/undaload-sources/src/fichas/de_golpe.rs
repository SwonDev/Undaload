//! Las fichas de muchas obras con pocas preguntas: Wikimedia admite unas pocas por segundo, y de una en una no llegan a tiempo. Se busca
//! cada título y, desde ahí, todo va junto: las fichas, los nombres que citan y de qué van, de cincuenta en cincuenta.
//! El servicio de consultas de Wikidata lo diría de una vez, pero pide a los programas que no lo usen.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, PoisonError};
use std::task::Poll;

use serde_json::{Map, Value, json};

use super::detalle::{
    self, Candidata, Cosa, Detalle, PorNombrar, con_resumen, en_la_wikipedia, leer_ficha, nombrar,
    recortar, todas,
};
use super::para_quien;
use super::{Lectura, Tipo, año_en, leer, texto};
use crate::autoria;
use crate::entera::Nombres;
use crate::magnet::encode_component;
use crate::net::transport::HttpTransport;
use crate::publicacion::nombre_llano;

/// Fichas que da Wikidata de una vez.
const FICHAS: usize = 50;
/// Fichas enteras que se leen en una respuesta: algunas ocupan medio mega.
const ENTERAS: usize = 20;
/// Las que se miran de cada título, entre las que se llaman justo así.
const DE_CADA_TITULO: usize = 6;
/// Nombres que se recuerdan: «terror», «inglés» o «macOS» salen en todas.
const RECORDADOS: usize = 6_000;
/// Resúmenes que da la Wikipedia de una vez.
const RESUMENES: usize = 20;
/// Una edición de un libro o un episodio no son la obra.
const NO_ES_LA_OBRA: [&str; 3] = ["Q3331189", "Q57933693", "Q21191270"];
/// Series de libros, de juegos y de películas. «El Señor de los Anillos» es las dos cosas, una serie y un libro.
const SERIES: [&str; 8] = [
    "Q1667921",
    "Q277759",
    "Q13593966",
    "Q614101",
    "Q14406742",
    "Q7058673",
    "Q24856",
    "Q196600",
];

impl Cosa {
    fn tipo(self) -> Tipo {
        match self {
            Self::Serie => Tipo::Serie,
            Self::Pelicula => Tipo::Pelicula,
            Self::Libro => Tipo::Libro,
            Self::Disco => Tipo::Disco,
            Self::Juego => Tipo::Juego,
            Self::Programa => Tipo::Programa,
        }
    }

    /// Se conoce por quien la firma más que por su año.
    fn se_firma(self) -> bool {
        matches!(self, Self::Libro | Self::Disco)
    }

    /// De qué clase son en Wikidata. Las que no están aquí se conocen por su descripción.
    fn clases(self) -> &'static [&'static str] {
        match self {
            Self::Serie => &[
                "Q5398426",
                "Q581714",
                "Q1259759",
                "Q63952888",
                "Q117467246",
                "Q15416",
                "Q526877",
            ],
            Self::Pelicula => &[
                "Q11424",
                "Q24862",
                "Q24869",
                "Q202866",
                "Q226730",
                "Q506240",
                "Q29168811",
                "Q20650540",
                "Q93204",
            ],
            Self::Libro => &[
                "Q7725634",
                "Q571",
                "Q8261",
                "Q47461344",
                "Q1004",
                "Q725377",
                "Q8274",
                "Q21198342",
            ],
            Self::Disco => &[
                "Q482994",
                "Q169930",
                "Q209939",
                "Q222910",
                "Q4176708",
                "Q134556",
                "Q7366",
                "Q105543609",
            ],
            Self::Juego => &["Q7889"],
            Self::Programa => &["Q7397", "Q166142", "Q341", "Q506883", "Q9135"],
        }
    }

    /// De qué clase es lo que se llama saga de una de estas.
    fn sagas(self) -> &'static [&'static str] {
        match self {
            Self::Pelicula => &detalle::SAGAS,
            Self::Libro => &["Q1667921", "Q277759", "Q13593966", "Q614101", "Q14406742"],
            Self::Juego => &["Q7058673"],
            Self::Serie | Self::Disco | Self::Programa => &[],
        }
    }
}

/// Lo que Wikidata dice de algo que se llama como una de las buscadas.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Asi {
    pub(super) id: String,
    /// Los nombres por los que ha salido.
    nombres: Vec<String>,
    clases: Vec<String>,
    /// En cuáles se ha publicado: la que vuelve a los cines tiene varios.
    años: Vec<u16>,
    autores: Vec<String>,
    dato: String,
    /// Dice en qué sistema funciona o qué versión tiene.
    funciona: bool,
    /// Cuánto se ha apuntado de ella, y si la cuenta la Wikipedia: lo que conoce todo el mundo tiene una ficha larga.
    apuntado: usize,
    con_articulo: bool,
}

impl Asi {
    fn tiene(&self, clases: &[&str]) -> bool {
        self.clases.iter().any(|c| clases.contains(&c.as_str()))
    }

    fn es(&self, cosa: Cosa) -> bool {
        if self.tiene(&NO_ES_LA_OBRA) {
            return false;
        }
        if self.tiene(cosa.clases()) {
            return true;
        }
        let dicho = Tipo::de(&self.dato);
        let funciona = cosa == Cosa::Programa && self.funciona && !self.tiene(Cosa::Juego.clases());
        !self.tiene(&SERIES) && (dicho == cosa.tipo() || funciona && dicho != Tipo::Juego)
    }

    /// De cuándo es: el año que dice su descripción o el primero en que se publicó.
    pub(super) fn año(&self) -> Option<u16> {
        año_en(&self.dato).or_else(|| self.años.iter().min().copied())
    }

    /// ¿La firma quien se dice? Vale el apellido, y no el nombre de pila.
    fn es_de_quien(&self, autor: &str) -> bool {
        let dicho = apellidado(autor);
        self.autores.iter().any(|a| {
            let suyo = apellidado(a);
            let (corto, largo) = if dicho.len() <= suyo.len() {
                (&dicho, &suyo)
            } else {
                (&suyo, &dicho)
            };
            !corto.is_empty()
                && corto.iter().all(|p| largo.contains(p))
                && (corto.len() > 1 || corto.last() == largo.last())
        })
    }

    /// Lo que ya se puede decir de ella sin su ficha.
    pub(super) fn por_ahora(&self) -> Detalle {
        Detalle {
            id: format!("wd:{}", self.id),
            nombre: self.nombres.first().cloned().unwrap_or_default(),
            año: self.año(),
            que_es: super::con_mayuscula(&self.dato),
            para_adultos: para_quien::dice_que_es_de_sexo(&self.dato),
            a_medias: true,
            ..Detalle::default()
        }
    }

    fn candidata(&self) -> Candidata {
        Candidata {
            id: format!("wd:{}", self.id),
            nombre: self.nombres.first().cloned().unwrap_or_default(),
            dato: if self.dato.is_empty() {
                self.autores.first().cloned().unwrap_or_default()
            } else {
                self.dato.clone()
            },
            año: self.año(),
        }
    }
}

/// Sus palabras sin iniciales: «J. K. Rowling» y «Rowling» son la misma.
fn apellidado(quien: &str) -> Vec<String> {
    let mut suyas = nombre_llano(quien);
    suyas.retain(|p| p.chars().count() > 2 || !p.is_ascii());
    suyas
}

#[derive(Debug, PartialEq)]
pub(super) enum Eleccion {
    Una(Asi),
    Varias(Vec<Candidata>),
    Ninguna,
}

/// Cuál de esas es la que se busca. Si no se puede decir sin duda, ninguna: sus datos serían los de otra.
pub(super) fn elegir(
    hay: &[Asi],
    titulo: &str,
    autor: Option<&str>,
    año: Option<u16>,
    cosa: Cosa,
) -> Eleccion {
    let nombres = Nombres::nuevos([titulo]);
    let suyas: Vec<&Asi> = hay
        .iter()
        .filter(|a| a.es(cosa) && a.nombres.iter().any(|n| nombres.es_uno(&nombre_llano(n))))
        .collect();
    if suyas.is_empty() {
        return Eleccion::Ninguna;
    }
    let autor = autor.filter(|a| !apellidado(a).is_empty());
    let de_autor = cosa.se_firma();
    let quedan: Vec<&Asi> = match (autor.filter(|_| de_autor), año) {
        // El año de un libro o de un disco suele ser el de su edición: con quien lo firma basta.
        (Some(quien), _) => {
            let firma: Vec<&Asi> = suyas
                .iter()
                .copied()
                .filter(|a| a.es_de_quien(quien))
                .collect();
            // Un disco y su canción se llaman igual.
            si_las_hay(firma, |a| cosa == Cosa::Disco && a.tiene(&["Q482994"]))
        }
        (None, Some(a)) => {
            let a_menos_de = |margen: u16| -> Vec<&Asi> {
                suyas
                    .iter()
                    .copied()
                    .filter(|x| x.año().is_some_and(|b| a.abs_diff(b) <= margen))
                    .collect()
            };
            // El estreno no es el mismo día en todas partes.
            let justas = a_menos_de(0);
            if justas.is_empty() {
                a_menos_de(1)
            } else {
                justas
            }
        }
        (None, None) if de_autor => Vec::new(),
        (None, None) => suyas.clone(),
    };
    let quedan = si_las_hay(quedan, |a| !a.tiene(&SERIES));
    // «El rey león», de 1994, son tres. Sin el año no se adivina.
    let esa = match quedan.as_slice() {
        [una] => Some(*una),
        _ => año.and_then(|_| la_conocida(&quedan)),
    };
    match esa {
        Some(una) => Eleccion::Una(una.clone()),
        None => Eleccion::Varias(suyas.iter().map(|a| a.candidata()).collect()),
    }
}

/// De varias del mismo nombre y del mismo año, la que conoce todo el mundo: la cuenta la Wikipedia y su ficha dice tres veces más que la de
/// cualquier otra. Si no está así de claro, ninguna.
fn la_conocida<'a>(hay: &[&'a Asi]) -> Option<&'a Asi> {
    const VECES: usize = 3;
    let mejor = hay.iter().max_by_key(|a| a.apuntado)?;
    let demas = hay.iter().filter(|a| a.id != mejor.id);
    let clara = demas
        .into_iter()
        .all(|a| mejor.apuntado >= VECES * a.apuntado.max(1));
    (mejor.con_articulo && clara).then_some(*mejor)
}

/// Solo las que cumplen eso, si hay alguna.
fn si_las_hay(hay: Vec<&Asi>, vale: impl Fn(&Asi) -> bool) -> Vec<&Asi> {
    if hay.iter().any(|a| vale(a)) {
        hay.into_iter().filter(|a| vale(a)).collect()
    } else {
        hay
    }
}

/// Lo que contesta Wikidata a varios títulos: en cada uno, las que se llaman justo así. Nada en los que no conteste.
pub(super) struct Halladas {
    /// Las fichas enteras, tal como vienen.
    fichas: Value,
    /// Por cada título, las suyas.
    pub(super) de: Vec<Option<Vec<Asi>>>,
}

/// Busca cada título y trae sus fichas. `con_autor`, si hace falta saber quién las firma para elegir.
pub(super) async fn buscar(
    red: &dyn HttpTransport,
    titulos: &[(&str, Cosa)],
    con_autor: bool,
) -> Halladas {
    let preguntas = titulos.iter().map(|(t, _)| super::buscar_lecturas(red, t));
    let salen = juntas(preguntas.collect()).await;
    let exactas: Vec<Option<Vec<Lectura>>> = salen
        .into_iter()
        .zip(titulos)
        .map(|(hay, (titulo, cosa))| {
            let nombres = Nombres::nuevos([*titulo]);
            let mut suyas: Vec<Lectura> = hay.ok()?;
            suyas.retain(|l| {
                l.se_llama(&nombres) && (l.tipo == cosa.tipo() || l.tipo == Tipo::Otra)
            });
            // Si no caben todas, antes las que ya dicen que son de esa clase.
            suyas.sort_by_key(|l| l.tipo != cosa.tipo());
            suyas.truncate(DE_CADA_TITULO);
            Some(suyas)
        })
        .collect();
    let mut ids: Vec<String> = Vec::new();
    for l in exactas.iter().flatten().flatten() {
        if !ids.contains(&l.id) {
            ids.push(l.id.clone());
        }
    }
    let fichas = las_fichas(red, &ids).await;
    let firmas: Vec<String> = ids
        .iter()
        .filter_map(|q| fichas.get(q))
        .flat_map(quienes_la_firman)
        .collect();
    let quienes = if con_autor {
        se_llaman(red, firmas).await
    } else {
        Ok(HashMap::new())
    };
    let de = exactas
        .into_iter()
        .zip(titulos)
        .map(|(suyas, (_, cosa))| {
            let quienes = match &quienes {
                Ok(suyos) => suyos,
                // Sin saber quién las firma no se puede elegir.
                Err(_) if cosa.se_firma() => return None,
                Err(_) => &HashMap::new(),
            };
            suyas?
                .into_iter()
                // Sin su ficha no se sabe si es la única: de ese título no se dice nada.
                .map(|l| Some(Asi::de(&l, fichas.get(&l.id)?, quienes)))
                .collect()
        })
        .collect();
    Halladas {
        fichas: json!({ "entities": fichas }),
        de,
    }
}

async fn las_fichas(red: &dyn HttpTransport, ids: &[String]) -> Map<String, Value> {
    let tandas = ids.chunks(ENTERAS).map(|tanda| async move {
        let url = format!(
            "{}&action=wbgetentities&props=labels%7Caliases%7Cdescriptions%7Cclaims%7Csitelinks&sitefilter=eswiki%7Cenwiki&languages=es%7Cen%7Cmul%7Ces-419%7Ces-mx%7Czh-cn%7Czh-hans&ids={}",
            super::WIKIDATA,
            tanda.join("%7C")
        );
        let v = leer(&autoria::pedir(red, url).await?)?;
        match v {
            Value::Object(mut v) => Ok(v.remove("entities")),
            _ => Err("ahora mismo no contesta".to_owned()),
        }
    });
    let mut todas = Map::new();
    for tanda in juntas(tandas.collect()).await {
        if let Ok(Some(Value::Object(suyas))) = tanda {
            todas.extend(suyas);
        }
    }
    todas
}

/// Quien escribe el libro o toca el disco.
fn quienes_la_firman(ficha: &Value) -> Vec<String> {
    let mut suyos = todas(ficha, "P50");
    suyos.extend(todas(ficha, "P175"));
    suyos
}

impl Asi {
    fn de(l: &Lectura, ficha: &Value, quienes: &HashMap<String, Nombrada>) -> Self {
        let años = ["P577", "P580"].iter().flat_map(|p| {
            let suyos = ficha.pointer(&format!("/claims/{p}"));
            suyos.and_then(Value::as_array).into_iter().flatten()
        });
        let hay = |p: &str| ficha.pointer(&format!("/claims/{p}/0")).is_some();
        Self {
            id: l.id.clone(),
            nombres: std::iter::once(&l.nombre)
                .chain(&l.tambien)
                .cloned()
                .collect(),
            clases: todas(ficha, "P31"),
            años: años
                .filter_map(|c| c.pointer("/mainsnak/datavalue/value/time")?.as_str())
                // «+1605-01-16T00:00:00Z»
                .filter_map(|t| t.strip_prefix('+')?.split('-').next()?.parse().ok())
                .collect(),
            autores: quienes_la_firman(ficha)
                .iter()
                .filter_map(|q| Some(quienes.get(q)?.0.clone()))
                .collect(),
            dato: l.dato.clone(),
            funciona: hay("P306") || hay("P348"),
            apuntado: ficha
                .get("claims")
                .and_then(Value::as_object)
                .map_or(0, Map::len),
            con_articulo: ficha
                .get("sitelinks")
                .and_then(Value::as_object)
                .is_some_and(|s| !s.is_empty()),
        }
    }
}

/// Las fichas enteras de esas, en su orden. Nada en las que no se puedan leer. Lo que no conteste las deja a medias.
pub(super) async fn enteras(
    red: &dyn HttpTransport,
    halladas: &Halladas,
    suyas: Vec<(&Asi, Cosa)>,
) -> Vec<Option<Detalle>> {
    let leidas: Vec<Option<Leida>> = suyas
        .into_iter()
        .map(|(a, cosa)| {
            let mut d = Detalle {
                id: format!("wd:{}", a.id),
                año: a.año(),
                ..Detalle::default()
            };
            let falta = leer_ficha(&halladas.fichas, &a.id, cosa, &mut d).ok()?;
            Some((cosa, d, falta))
        })
        .collect();
    let hay = || leidas.iter().flatten();
    let paginas = |cual: fn(&PorNombrar) -> Option<&String>| -> Vec<String> {
        hay().filter_map(|(.., f)| cual(f).cloned()).collect()
    };
    let en_espanol = paginas(|f| f.pagina.as_ref());
    let en_ingles = paginas(|f| f.en_ingles.as_ref().filter(|_| f.pagina.is_none()));
    let de_tele = hay().map(|(.., f)| async {
        match f.tvmaze {
            Some(n) => detalle::en_tvmaze(red, n).await.map(Some),
            None => Ok(None),
        }
    });
    let (nombres, sagas, aqui, fuera, series) = tokio::join!(
        se_llaman(red, hay().flat_map(|(.., f)| f.ids().cloned()).collect()),
        las_series(red, hay().flat_map(|(.., f)| f.series.clone()).collect()),
        resumenes(red, "es", &en_espanol),
        resumenes(red, "en", &en_ingles),
        juntas(de_tele.collect()),
    );
    let mut series = series.into_iter();
    let fallo = nombres.is_err() || sagas.is_err();
    let (nombres, sagas) = (nombres.unwrap_or_default(), sagas.unwrap_or_default());
    let rotulos: HashMap<String, String> = nombres
        .iter()
        .map(|(q, (nombre, _))| (q.clone(), nombre.clone()))
        .collect();
    leidas
        .into_iter()
        .map(|leida| {
            let (cosa, mut d, falta) = leida?;
            d.a_medias = fallo
                || falta.pagina.is_some() && aqui.is_err()
                || falta.pagina.is_none() && falta.en_ingles.is_some() && fuera.is_err();
            nombrar(&mut d, &falta, &rotulos);
            d.saga = falta.series.iter().find_map(|q| {
                let (nombre, clases) = sagas.get(q)?;
                let es = clases.iter().any(|c| cosa.sagas().contains(&c.as_str()));
                es.then(|| nombre.clone())
            });
            let de = |donde: &Result<HashMap<String, String>, String>, pagina: &Option<String>| {
                let suyo = donde.as_ref().ok()?.get(pagina.as_ref()?)?;
                Some(suyo.clone())
            };
            let resumen = de(&aqui, &falta.pagina).unwrap_or_default();
            con_resumen(&mut d, &falta, resumen);
            if let Some(suyo) = de(&fuera, &falta.en_ingles)
                && let Some(p) = &falta.en_ingles
            {
                d.en_ingles = suyo;
                d.fuentes.insert(0, en_la_wikipedia("en", p));
            }
            d.mirar_si_es_de_adultos();
            match series.next() {
                Some(Ok(Some(suya))) => con_lo_de_la_tele(&mut d, suya),
                Some(Err(_)) => d.a_medias = true,
                _ => {}
            }
            Some(d)
        })
        .collect()
}

type Leida = (Cosa, Detalle, PorNombrar);

/// TVmaze sabe lo que duran los episodios y de qué hace cada uno.
fn con_lo_de_la_tele(d: &mut Detalle, suya: Detalle) {
    d.minutos = suya.minutos.or(d.minutos);
    if !suya.reparto.is_empty() {
        d.reparto = suya.reparto;
    }
    if d.generos.is_empty() {
        d.generos = suya.generos;
    }
    d.para_adultos |= suya.para_adultos;
    (d.nota, d.serie) = (suya.nota, suya.serie);
    d.fuentes.extend(suya.fuentes);
}

/// Espera a todas a la vez y las da en su orden.
async fn juntas<F: Future>(preguntas: Vec<F>) -> Vec<F::Output> {
    let mut faltan: Vec<_> = preguntas.into_iter().map(|f| Some(Box::pin(f))).collect();
    let mut salen: Vec<Option<F::Output>> = faltan.iter().map(|_| None).collect();
    std::future::poll_fn(|cx| {
        for (pregunta, sale) in faltan.iter_mut().zip(&mut salen) {
            if let Some(f) = pregunta
                && let Poll::Ready(v) = f.as_mut().poll(cx)
            {
                (*sale, *pregunta) = (Some(v), None);
            }
        }
        if faltan.iter().all(Option::is_none) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    salen.into_iter().flatten().collect()
}

/// Cómo se llama, en español si se puede, y de qué clases es.
type Nombrada = (String, Vec<String>);

/// Los nombres de esas fichas. Los que ya se saben no se vuelven a pedir.
async fn se_llaman(
    red: &dyn HttpTransport,
    ids: Vec<String>,
) -> Result<HashMap<String, Nombrada>, String> {
    static YA: Mutex<Option<HashMap<String, Nombrada>>> = Mutex::new(None);
    let coger = || YA.lock().unwrap_or_else(PoisonError::into_inner);
    let ids: BTreeSet<String> = ids.into_iter().collect();
    let mut salen: HashMap<String, Nombrada> = {
        let mut ya = coger();
        let ya = ya.get_or_insert_default();
        let suyo = |q: &String| Some((q.clone(), ya.get(q)?.clone()));
        ids.iter().filter_map(suyo).collect()
    };
    let faltan: Vec<String> = ids.into_iter().filter(|q| !salen.contains_key(q)).collect();
    let nuevos = nombradas(red, "labels", &faltan).await?;
    let mut ya = coger();
    let ya = ya.get_or_insert_default();
    if ya.len() + nuevos.len() > RECORDADOS {
        ya.clear();
    }
    ya.extend(nuevos.clone());
    salen.extend(nuevos);
    Ok(salen)
}

/// Las series de las que forman parte, con sus clases: así se sabe cuál es una saga.
async fn las_series(
    red: &dyn HttpTransport,
    mut ids: Vec<String>,
) -> Result<HashMap<String, Nombrada>, String> {
    ids.sort_unstable();
    ids.dedup();
    nombradas(red, "labels%7Cclaims", &ids).await
}

async fn nombradas(
    red: &dyn HttpTransport,
    que: &str,
    ids: &[String],
) -> Result<HashMap<String, Nombrada>, String> {
    let tandas = ids.chunks(FICHAS).map(|tanda| async move {
        let url = format!(
            "{}&action=wbgetentities&props={que}&languages=es%7Cen%7Cmul&ids={}",
            super::WIKIDATA,
            tanda.join("%7C")
        );
        leer(&autoria::pedir(red, url).await?)
    });
    let mut salen = HashMap::new();
    for v in juntas(tandas.collect()).await {
        let v = v?;
        if v.get("entities").is_none() {
            return Err("ahora mismo no contesta".to_owned());
        }
        for (id, nombres, _) in super::nombres_de(&v) {
            let clases = v
                .pointer(&format!("/entities/{id}"))
                .map(|f| todas(f, "P31"))
                .unwrap_or_default();
            if let Some(nombre) = nombres.into_iter().next() {
                salen.insert(id, (nombre, clases));
            }
        }
    }
    Ok(salen)
}

/// El principio de esas páginas de la Wikipedia, por su título.
async fn resumenes(
    red: &dyn HttpTransport,
    lengua: &str,
    paginas: &[String],
) -> Result<HashMap<String, String>, String> {
    let mut salen = HashMap::new();
    for tanda in paginas.chunks(RESUMENES) {
        let titulos: Vec<String> = tanda.iter().map(|p| encode_component(p)).collect();
        let url = format!(
            "https://{lengua}.wikipedia.org/w/api.php?format=json&maxlag=5&action=query&prop=extracts&exintro=1&explaintext=1&exlimit=max&titles={}",
            titulos.join("%7C")
        );
        let v = leer(&autoria::pedir(red, url).await?)?;
        let Some(suyas) = v.pointer("/query/pages").and_then(Value::as_object) else {
            return Err("la Wikipedia no ha contestado".to_owned());
        };
        for p in suyas.values() {
            let dice = recortar(texto(p, "extract"));
            if !dice.is_empty() {
                salen.insert(texto(p, "title").to_owned(), dice);
            }
        }
    }
    Ok(salen)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn cinta(id: &str, dato: &str, apuntado: usize, con_articulo: bool) -> Asi {
        Asi {
            id: id.to_owned(),
            nombres: vec!["El rey león".to_owned()],
            clases: vec!["Q11424".to_owned()],
            años: vec![1994],
            autores: Vec::new(),
            dato: dato.to_owned(),
            funciona: false,
            apuntado,
            con_articulo,
        }
    }

    /// Con el año y todo no se enseñaba, porque hay tres de 1994 que se llaman así.
    #[test]
    fn entre_varias_del_mismo_ano_vale_la_que_conoce_todo_el_mundo() {
        let elige = |hay: &[Asi], año| elegir(hay, "El rey león", None, año, Cosa::Pelicula);
        let conocida = cinta("Q1", "película de animación de 1994", 120, true);
        let hay = [
            cinta("Q2", "película de 1994", 9, false),
            conocida.clone(),
            cinta("Q3", "película de 1994", 22, true),
        ];
        assert_eq!(elige(&hay, Some(1994)), Eleccion::Una(conocida.clone()));
        // Sin el año, o si no está así de claro, no se elige.
        assert!(matches!(elige(&hay, None), Eleccion::Varias(_)));
        let parecidas = [conocida.clone(), cinta("Q3", "película de 1994", 60, true)];
        assert!(matches!(elige(&parecidas, Some(1994)), Eleccion::Varias(_)));
        let sin_articulo = [
            cinta("Q1", "película de 1994", 120, false),
            cinta("Q3", "película de 1994", 9, true),
        ];
        assert!(matches!(
            elige(&sin_articulo, Some(1994)),
            Eleccion::Varias(_)
        ));
    }
}
