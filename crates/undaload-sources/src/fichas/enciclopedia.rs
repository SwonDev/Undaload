//! Qué es una obra según `DBpedia`, que guarda en sus propios servidores lo que dice la Wikipedia en inglés. Es la que queda
//! cuando no contestan Wikipedia ni Wikidata, y en una pregunta da los nombres de la obra en otros idiomas, el año, quién la
//! dirige y de qué va, en inglés. CC BY-SA 3.0: se nombra y se enlaza.
//!
//! Sus datos sueltos no son de fiar (de «Nosferatu» da una duración negativa): solo se usa lo que dicen sus categorías y su
//! primer párrafo, y ante la duda, nada.

use serde_json::Value;

use super::{Tipo, leer};
use crate::autoria;
use crate::entera::Nombres;
use crate::magnet::encode_component;
use crate::net::transport::HttpTransport;
use crate::publicacion::nombre_llano;
use crate::texto::cambia_el_sentido;

const BUSCADOR: &str = "https://lookup.dbpedia.org/api/search";
/// La que habla de lo mismo que la Wikipedia en inglés. Las de otros idiomas vienen vacías.
const RECURSO: &str = "http://dbpedia.org/resource/";
/// Obras que se leen de una respuesta.
const OBRAS: usize = 10;
/// Letras de lo que cuenta.
const RESUMEN: usize = 1_200;

/// Una obra que se llama así o parecido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Encontrada {
    /// Su página, sin la dirección: «Pan's_Labyrinth».
    pub recurso: String,
    pub nombre: String,
    /// Cómo más se busca: su título en otros idiomas, y también erratas.
    pub otros: Vec<String>,
    pub tipo: Tipo,
    pub año: Option<u16>,
    pub direccion: Vec<String>,
    /// En inglés.
    pub resumen: String,
}

impl Encontrada {
    /// La página que hay que enlazar.
    #[must_use]
    pub fn pagina(&self) -> String {
        format!(
            "https://dbpedia.org/page/{}",
            encode_component(&self.recurso)
        )
    }
}

/// Lo que hay con ese título.
///
/// # Errors
/// Si no contesta o no se entiende.
pub async fn buscar(red: &dyn HttpTransport, titulo: &str) -> Result<Vec<Encontrada>, String> {
    let url = format!(
        "{BUSCADOR}?format=json_raw&maxResults={OBRAS}&query={}",
        encode_component(titulo)
    );
    encontradas(&autoria::pedir(red, url).await?)
}

/// Lee lo que contesta el buscador.
///
/// # Errors
/// Si no se entiende.
pub fn encontradas(cuerpo: &str) -> Result<Vec<Encontrada>, String> {
    let v = leer(cuerpo)?;
    let obras = v
        .get("docs")
        .and_then(Value::as_array)
        .ok_or("la ficha no se entiende")?;
    Ok(obras.iter().take(OBRAS).filter_map(una).collect())
}

/// La que es, sin duda: de ese tipo, con ese nombre y, si se sabe el año, del mismo o del de al lado. Si hay más de una,
/// ninguna. Sin poder comprobar el año, tampoco si solo coincide por otro nombre o si hay otra que empieza igual: «Nosferatu»
/// podría ser cualquiera de las cuatro.
#[must_use]
pub fn la_de<'a>(
    hay: &'a [Encontrada],
    titulo: &str,
    año: Option<u16>,
    tipo: Tipo,
) -> Option<&'a Encontrada> {
    let nombres = Nombres::nuevos([titulo]);
    let exacta = |n: &str| nombres.es_uno(&nombre_llano(sin_aclarar(n)));
    let escrito = nombre_llano(titulo);
    let empieza = |e: &&Encontrada| e.tipo == tipo && nombre_llano(&e.nombre).starts_with(&escrito);
    let la_unica = hay.iter().filter(empieza).count() <= 1;
    let mut suyas = hay.iter().filter(|e| {
        let por_su_nombre = exacta(&e.nombre);
        let cuadra = match (año, e.año) {
            (Some(a), Some(b)) => a.abs_diff(b) <= 1,
            // Los demás nombres los pone cualquiera: «The pale man» lleva a «El laberinto del fauno».
            _ => por_su_nombre && la_unica,
        };
        e.tipo == tipo && cuadra && (por_su_nombre || e.otros.iter().any(|n| exacta(n)))
    });
    let una = suyas.next()?;
    suyas.next().is_none().then_some(una)
}

fn una(v: &Value) -> Option<Encontrada> {
    let recurso = textos(v, "resource").next()?.strip_prefix(RECURSO)?;
    let nombre = limpio(textos(v, "label").next()?, 300);
    let categorias: Vec<&str> = textos(v, "category")
        .filter_map(|c| Some(c.rsplit_once("Category:")?.1))
        .collect();
    let tipo = textos(v, "typeName").find_map(por_su_clase).or_else(|| {
        CLASES.iter().find_map(|(fin, tipo)| {
            categorias
                .iter()
                .any(|c| año_de(c, fin).is_some())
                .then_some(*tipo)
        })
    })?;
    if recurso.is_empty() || recurso.len() > 300 || nombre.is_empty() {
        return None;
    }
    Some(Encontrada {
        recurso: recurso.to_owned(),
        nombre: sin_aclarar(&nombre).to_owned(),
        otros: textos(v, "redirectlabel")
            .take(60)
            .map(|n| limpio(n, 300))
            .filter(|n| !n.is_empty())
            .collect(),
        año: su_año(&categorias, tipo),
        direccion: categorias
            .iter()
            .filter_map(|c| c.strip_prefix("Films_directed_by_"))
            .map(|n| limpio(&n.replace('_', " "), 120))
            .take(3)
            .collect(),
        resumen: textos(v, "comment")
            .next()
            .map(|c| limpio(c, RESUMEN))
            .unwrap_or_default(),
        tipo,
    })
}

/// Con qué acaban las categorías que dicen de qué año es algo, y qué es: «2006_drama_films», «1887_novels».
const CLASES: [(&str, Tipo); 9] = [
    ("films", Tipo::Pelicula),
    ("television_series_debuts", Tipo::Serie),
    ("anime_television_series_debuts", Tipo::Serie),
    ("novels", Tipo::Libro),
    ("books", Tipo::Libro),
    ("comics_debuts", Tipo::Libro),
    ("video_games", Tipo::Juego),
    ("software", Tipo::Programa),
    ("albums", Tipo::Disco),
];

fn por_su_clase(clase: &str) -> Option<Tipo> {
    Some(match clase {
        "Film" => Tipo::Pelicula,
        "TelevisionShow" => Tipo::Serie,
        "Book" | "Novel" | "Comic" | "Manga" | "Play" | "Poem" => Tipo::Libro,
        "VideoGame" => Tipo::Juego,
        "Software" => Tipo::Programa,
        "Album" | "Single" | "Song" => Tipo::Disco,
        "Band" | "MusicalArtist" => Tipo::Artista,
        "Writer" => Tipo::Autoria,
        _ => return None,
    })
}

/// «2006_drama_films» es de 2006; «2000s_Spanish_films» no dice el año.
fn año_de(categoria: &str, fin: &str) -> Option<u16> {
    let (año, resto) = categoria.split_once('_')?;
    let suya = resto
        .strip_suffix(fin)
        .is_some_and(|antes| antes.is_empty() || antes.ends_with('_'));
    let año: u16 = año.parse().ok()?;
    (suya && (1_000..2_100).contains(&año)).then_some(año)
}

/// El año en el que coinciden las suyas. Si dicen años que no van seguidos, ninguno.
fn su_año(categorias: &[&str], tipo: Tipo) -> Option<u16> {
    let años = || {
        let fines = CLASES.iter().filter(|(_, t)| *t == tipo);
        fines.flat_map(|(fin, _)| categorias.iter().filter_map(|c| año_de(c, fin)))
    };
    let (primero, ultimo) = (años().min()?, años().max()?);
    (ultimo - primero <= 1).then_some(primero)
}

/// Sin lo que se añade para distinguirla: «Nosferatu (1922 film)» es «Nosferatu».
fn sin_aclarar(nombre: &str) -> &str {
    nombre
        .strip_suffix(')')
        .and_then(|n| n.rsplit_once(" ("))
        .map_or(nombre, |(antes, _)| antes)
        .trim()
}

fn textos<'a>(v: &'a Value, campo: &str) -> impl Iterator<Item = &'a str> {
    let suyos = v.get(campo).and_then(Value::as_array);
    suyos.into_iter().flatten().filter_map(Value::as_str)
}

/// Viene de internet: en un renglón, sin letras que cambien el sentido de lo que se lee, y hasta donde cabe una palabra.
fn limpio(texto: &str, tope: usize) -> String {
    let seguido = texto
        .chars()
        .filter(|c| !cambia_el_sentido(*c) && (!c.is_control() || c.is_whitespace()))
        .take(tope * 2)
        .collect::<String>();
    let seguido = seguido.split_whitespace().collect::<Vec<_>>().join(" ");
    match seguido.char_indices().nth(tope) {
        None => seguido,
        Some((corte, _)) => {
            let hasta = seguido[..corte].rfind(' ').unwrap_or(corte);
            format!("{}…", &seguido[..hasta])
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const DE_VERDAD: &str = include_str!("../../tests/fixtures/dbpedia_busca.json");

    /// Por su título en España, sin que la ficha diga qué es: lo dicen sus categorías.
    #[test]
    fn encuentra_una_pelicula_por_su_titulo_en_espanol() {
        let hay = encontradas(DE_VERDAD).expect("se entiende");
        let una = la_de(&hay, "El laberinto del fauno", Some(2006), Tipo::Pelicula);
        let una = una.expect("está");
        assert_eq!(una.nombre, "Pan's Labyrinth");
        assert_eq!((una.año, una.tipo), (Some(2006), Tipo::Pelicula));
        assert!(una.resumen.starts_with("Pan's Labyrinth (Spanish:"));
        assert!(una.resumen.contains("Guillermo del Toro"));
        assert_eq!(una.pagina(), "https://dbpedia.org/page/Pan%27s_Labyrinth");
    }

    #[test]
    fn de_varias_que_se_llaman_igual_solo_la_de_ese_ano_y_ese_tipo() {
        let hay = encontradas(DE_VERDAD).expect("se entiende");
        let de = |año, tipo| la_de(&hay, "Nosferatu", año, tipo).map(|e| e.recurso.as_str());
        assert_eq!(de(Some(1922), Tipo::Pelicula), Some("Nosferatu"));
        let suya = la_de(&hay, "Nosferatu", Some(1922), Tipo::Pelicula).expect("está");
        assert_eq!(suya.direccion, ["F. W. Murnau"]);
        // La de 2024 no ha salido: no vale la de 1922.
        assert_eq!(de(Some(2024), Tipo::Pelicula), None);
        assert_eq!(de(Some(1922), Tipo::Libro), None);
        // «Nosferatu, el vampiro», de 1979, se llama de otra manera.
        assert_eq!(de(Some(1979), Tipo::Pelicula), None);
    }

    /// Por un nombre que no es el suyo hace falta que cuadre el año: esos los pone cualquiera.
    #[test]
    fn por_otro_nombre_y_sin_ano_no_se_da_por_buena() {
        let hay = encontradas(DE_VERDAD).expect("se entiende");
        for nombre in ["The pale man", "El laberinto del fauno", "Nosferatu"] {
            assert_eq!(la_de(&hay, nombre, None, Tipo::Pelicula), None, "{nombre}");
        }
        let suya = la_de(&hay, "Pan's Labyrinth", None, Tipo::Pelicula);
        assert!(suya.is_some(), "por el suyo y sin otra que empiece así");
    }

    #[test]
    fn el_ano_sale_de_sus_categorias_y_si_no_coinciden_no_se_dice() {
        let de = |categorias: &[&str]| su_año(categorias, Tipo::Pelicula);
        assert_eq!(
            de(&["2000s_Spanish_films", "2006_drama_films", "2006_films"]),
            Some(2006)
        );
        assert_eq!(de(&["1927_films", "1926_German_films"]), Some(1926));
        assert_eq!(de(&["1927_films", "1984_films"]), None);
        assert_eq!(de(&["1922_novels", "Films_set_in_1922"]), None);
        assert_eq!(de(&["1922_microfilms"]), None);
    }

    /// Lo que llega de fuera no rompe nada ni cuela marcas.
    #[test]
    fn lo_que_no_vale_se_descarta() {
        assert!(encontradas("<html>").is_err());
        assert!(encontradas("{}").is_err());
        assert_eq!(encontradas(r#"{"docs":[]}"#), Ok(Vec::new()));
        let raras = r#"{"docs":[
            {"resource":["http://otra.example/resource/X"],"label":["X"],"typeName":["Film"]},
            {"resource":["http://dbpedia.org/resource/X"],"typeName":["Film"]},
            {"resource":["http://dbpedia.org/resource/X"],"label":["X"],"typeName":["Place"]},
            {"resource":["http://dbpedia.org/resource/Y"],"label":["Y\u202e (film)"],"typeName":["Film"],"comment":["a\nb"]}
        ]}"#;
        let hay = encontradas(raras).expect("se entiende");
        assert_eq!(hay.len(), 1);
        assert_eq!(
            (hay[0].nombre.as_str(), hay[0].resumen.as_str()),
            ("Y", "a b")
        );
        let largo = limpio(&"palabra ".repeat(400), 100);
        assert!(largo.chars().count() <= 101 && largo.ends_with("palabra…"));
    }
}
