//! Si una obra consta en las fichas públicas y, si no, cuáles se llaman parecido. Que no conteste nadie no es que no exista: eso es un error.

use serde_json::Value;

use super::detalle::{self, Candidata, Detalle, Hallada, Que};
use super::{Tipo, enciclopedia, leer, legible, texto};
use crate::autoria;
use crate::entera::Nombres;
use crate::magnet::encode_component;
use crate::net::transport::HttpTransport;
use crate::publicacion::nombre_llano;

/// Las que se dan de las que se llaman parecido.
const PARECIDAS: usize = 6;
/// Artículos que se leen de una consulta, y letras de cada uno.
const ARTICULOS: usize = 4;
const LETRAS: usize = 700;
/// Párrafos que se dan de lo que se pregunta.
const PARRAFOS: usize = 3;

/// Lo que dicen las fichas de un título.
#[derive(Clone, Debug, PartialEq)]
pub enum Consta {
    /// Se llama así y, si se ha dicho un año, es de ese.
    Es(Box<Detalle>),
    /// Hay con ese título, y no se puede decir que sea la que se pide: son varias, ninguna es de ese año o solo coincide el
    /// nombre original.
    Varias(Vec<Candidata>),
    /// No consta ninguna que se llame así. Estas se llaman parecido.
    NoConsta(Vec<Candidata>),
}

/// Pregunta por el título y por el original. Una de otro año, o que solo se llama como el original que se cree, se da a elegir y
/// no por buena: el año y el original los puede haber puesto alguien de memoria.
///
/// # Errors
/// Si no contesta quien puede saberlo: entonces no se sabe.
pub async fn consta(
    red: &dyn HttpTransport,
    titulo: &str,
    original: Option<&str>,
    año: Option<u16>,
    que: Que,
) -> Result<Consta, String> {
    let nombres = [Some(titulo), original];
    let mut hay: Vec<Candidata> = Vec::new();
    // Con el año que se cree y, si no sale ninguna, sin él.
    for a in [año, None] {
        for nombre in nombres.into_iter().flatten() {
            match detalle::averiguar(red, nombre, a, que).await? {
                Hallada::Una(d) if a == año && se_llama(&d, titulo) => return Ok(Consta::Es(d)),
                Hallada::Una(d) => hay.push(Candidata {
                    id: d.id,
                    nombre: d.nombre,
                    dato: d.que_es,
                    año: d.año,
                }),
                Hallada::Varias(v) => hay.extend(v),
                Hallada::Ninguna => {}
            }
        }
        if !hay.is_empty() || año.is_none() {
            break;
        }
    }
    if hay.is_empty() {
        hay = en_otras(red, titulo, que).await?;
    }
    if !hay.is_empty() {
        let mut vistas = Vec::new();
        hay.retain(|c| {
            let nueva = !vistas.contains(&c.id);
            vistas.push(c.id.clone());
            nueva
        });
        return Ok(Consta::Varias(hay));
    }
    Ok(Consta::NoConsta(parecidas(red, titulo, que).await?))
}

/// ¿Es ese uno de sus nombres?
fn se_llama(d: &Detalle, titulo: &str) -> bool {
    let nombres = Nombres::nuevos([titulo]);
    std::iter::once(&d.nombre)
        .chain(&d.otros)
        .any(|n| nombres.es_uno(&nombre_llano(n)))
}

/// Donde no se ha mirado: de una serie, en Wikidata, que a `TVmaze` le faltan muchas de aquí; y de las dos, en `DBpedia`. Que esta
/// no conteste no impide decir que no consta: es una más.
async fn en_otras(
    red: &dyn HttpTransport,
    titulo: &str,
    que: Que,
) -> Result<Vec<Candidata>, String> {
    let tipo = match que {
        Que::Serie => Tipo::Serie,
        Que::Pelicula => Tipo::Pelicula,
    };
    let nombres = Nombres::nuevos([titulo]);
    let es = |n: &str| nombres.es_uno(&nombre_llano(n));
    if que == Que::Serie {
        let suyas = super::buscar_lecturas(red, titulo).await?;
        let hay: Vec<Candidata> = suyas
            .into_iter()
            .filter(|l| l.tipo == tipo && es(&l.nombre))
            .map(|l| Candidata {
                id: format!("wd:{}", l.id),
                año: super::año_en(&l.dato),
                nombre: l.nombre,
                dato: l.dato,
            })
            .collect();
        if !hay.is_empty() {
            return Ok(hay);
        }
    }
    let hay = enciclopedia::buscar(red, titulo).await.unwrap_or_default();
    Ok(hay
        .into_iter()
        .filter(|e| e.tipo == tipo && (es(&e.nombre) || e.otros.iter().any(|n| es(n))))
        .map(|e| Candidata {
            id: format!("dbp:{}", e.recurso),
            dato: e.direccion.join(", "),
            nombre: e.nombre,
            año: e.año,
        })
        .collect())
}

/// «Ocho apellidos gallegos» no consta; por «Ocho apellidos» salen las que sí. Se quitan palabras del final mientras queden dos que
/// digan algo: por «El de la» saldría cualquier cosa.
async fn parecidas(
    red: &dyn HttpTransport,
    titulo: &str,
    que: Que,
) -> Result<Vec<Candidata>, String> {
    let palabras: Vec<&str> = titulo.split_whitespace().collect();
    let dicen = |hasta: usize| {
        let suyas = palabras[..hasta].iter();
        suyas.filter(|p| p.chars().count() > 3).count()
    };
    let mut hay = detalle::candidatas(red, titulo, que).await?;
    for quedan in (2..palabras.len()).rev().filter(|n| dicen(*n) >= 2) {
        if !hay.is_empty() {
            break;
        }
        hay = detalle::candidatas(red, &palabras[..quedan].join(" "), que).await?;
    }
    hay.truncate(PARECIDAS);
    Ok(hay)
}

/// Un artículo de la Wikipedia, con los párrafos que hablan de lo que se busca.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Articulo {
    pub titulo: String,
    pub dice: Vec<String>,
    pub url: String,
}

/// Lo que dice la Wikipedia en ese idioma de un tema. Del artículo que mejor casa, su principio y los párrafos con `dato`; de los demás, su
/// principio.
///
/// # Errors
/// Si no contesta o no se entiende.
pub async fn wikipedia(
    red: &dyn HttpTransport,
    idioma: &str,
    tema: &str,
    dato: &str,
) -> Result<Vec<Articulo>, String> {
    let idioma = match idioma {
        "en" | "zh" => idioma,
        _ => "es",
    };
    let api = format!(
        "https://{idioma}.wikipedia.org/w/api.php?format=json&maxlag=5&action=query&prop=extracts&explaintext=1&redirects=1"
    );
    let url = format!(
        "{api}&exintro=1&exlimit=max&generator=search&gsrlimit={ARTICULOS}&gsrsearch={}",
        encode_component(tema.trim())
    );
    let v = leer(&autoria::pedir(red, url).await?)?;
    let mut paginas: Vec<&Value> = v
        .pointer("/query/pages")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|p| p.values())
        .collect();
    // El orden en que casan va aparte.
    paginas.sort_by_key(|p| p["index"].as_u64().unwrap_or(u64::MAX));
    let mut suyos: Vec<Articulo> = paginas
        .into_iter()
        .filter_map(|p| {
            let titulo = legible(p, "title");
            let url = format!(
                "https://{idioma}.wikipedia.org/wiki/{}",
                encode_component(&titulo.replace(' ', "_"))
            );
            let dice: Vec<String> = parrafos(texto(p, "extract")).take(1).collect();
            (!titulo.is_empty() && !dice.is_empty()).then_some(Articulo { titulo, dice, url })
        })
        .collect();
    let Some(primero) = suyos.first_mut().filter(|_| !dato.trim().is_empty()) else {
        return Ok(suyos);
    };
    let url = format!("{api}&titles={}", encode_component(&primero.titulo));
    // Sin el artículo entero queda su principio.
    if let Ok(cuerpo) = autoria::pedir(red, url).await
        && let Ok(v) = leer(&cuerpo)
        && let Some(entero) = v
            .pointer("/query/pages")
            .and_then(Value::as_object)
            .and_then(|p| p.values().next())
    {
        let hablan = los_que_hablan_de(texto(entero, "extract"), dato);
        for parrafo in hablan {
            if !primero.dice.contains(&parrafo) {
                primero.dice.push(parrafo);
            }
        }
    }
    Ok(suyos)
}

fn parrafos(entero: &str) -> impl Iterator<Item = String> + '_ {
    entero.lines().filter_map(|l| {
        let limpio: String = l
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .filter(|c| !crate::texto::cambia_el_sentido(*c) && !c.is_control() && *c != '\u{200b}')
            .take(LETRAS)
            .collect();
        // Lo corto es el título de un apartado.
        (limpio.chars().count() > 60).then_some(limpio)
    })
}

/// Los párrafos con más palabras de esas, en el orden del artículo.
fn los_que_hablan_de(entero: &str, dato: &str) -> Vec<String> {
    let busca: Vec<String> = nombre_llano(dato)
        .into_iter()
        // «De», «con»; en chino una palabra son dos letras.
        .filter(|p| p.chars().count() > 3 || !p.is_ascii())
        .collect();
    let mut hay: Vec<(usize, usize, String)> = parrafos(entero)
        .enumerate()
        .filter_map(|(n, p)| {
            let suyas = nombre_llano(&p);
            let cuantas = busca.iter().filter(|b| suyas.contains(b)).count();
            (cuantas > 0).then_some((cuantas, n, p))
        })
        .collect();
    hay.sort_by_key(|(cuantas, n, _)| (std::cmp::Reverse(*cuantas), *n));
    hay.truncate(PARRAFOS);
    hay.sort_by_key(|(_, n, _)| *n);
    hay.into_iter().map(|(.., p)| p).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::pruebas::Contesta;
    use super::*;

    fn salen(cuales: &[(&str, &str, &str)]) -> Value {
        let hay: Vec<Value> = cuales
            .iter()
            .map(|(id, nombre, dato)| json!({"id": id, "label": nombre, "description": dato}))
            .collect();
        json!({ "search": hay })
    }

    fn ficha(id: &str, nombre: &str, dato: &str) -> Value {
        json!({"entities": {id: {"labels": {"es": {"value": nombre}}, "descriptions": {"es": {"value": dato}}}}})
    }

    fn nada_en_dbpedia() -> (&'static str, u16, Value) {
        ("lookup.dbpedia.org", 200, json!({"docs": []}))
    }

    /// No consta, y con el título entero no sale ni una parecida: hay que preguntar por el principio.
    #[tokio::test]
    async fn la_que_no_consta_da_las_de_su_saga() {
        let red = Contesta(vec![
            ("search=Ocho%20apellidos%20gallegos", 200, salen(&[])),
            (
                "search=Ocho%20apellidos&",
                200,
                salen(&[
                    (
                        "Q1",
                        "Ocho apellidos vascos",
                        "película de 2014 dirigida por Emilio Martínez-Lázaro",
                    ),
                    (
                        "Q2",
                        "Ocho apellidos catalanes",
                        "película de 2015 dirigida por Emilio Martínez-Lázaro",
                    ),
                    (
                        "Q3",
                        "Ocho apellidos marroquís",
                        "película de 2023 de Álvaro Fernández Armero",
                    ),
                ]),
            ),
            nada_en_dbpedia(),
        ]);
        let fin = consta(
            &red,
            "Ocho apellidos gallegos",
            None,
            Some(2025),
            Que::Pelicula,
        )
        .await;
        let Ok(Consta::NoConsta(hay)) = fin else {
            panic!("{fin:?}");
        };
        let sale: Vec<_> = hay.iter().map(|c| (c.nombre.as_str(), c.año)).collect();
        assert_eq!(
            sale,
            [
                ("Ocho apellidos vascos", Some(2014)),
                ("Ocho apellidos catalanes", Some(2015)),
                ("Ocho apellidos marroquís", Some(2023)),
            ]
        );
    }

    /// Que no contesten no es que no conste, tampoco si lo que falla es buscar las parecidas.
    #[tokio::test]
    async fn si_no_contestan_no_se_dice_que_no_consta() {
        let caidas = [
            vec![("wikidata.org", 500, json!({}))],
            vec![
                ("search=Ocho%20apellidos%20gallegos", 200, salen(&[])),
                nada_en_dbpedia(),
                ("wikidata.org", 500, json!({})),
            ],
        ];
        for red in caidas {
            let red = Contesta(red);
            let fin = consta(&red, "Ocho apellidos gallegos", None, None, Que::Pelicula);
            assert!(fin.await.is_err());
        }
    }

    /// De otro año no es la que se pide, y si solo coincide el original que se ha supuesto, tampoco.
    #[tokio::test]
    async fn la_de_otro_ano_o_solo_por_su_original_se_da_a_elegir() {
        let dato = "película de 1922 dirigida por F. W. Murnau";
        let red = || {
            Contesta(vec![
                ("search=Nosferatu", 200, salen(&[("Q9", "Nosferatu", dato)])),
                ("ids=Q9", 200, ficha("Q9", "Nosferatu", dato)),
                ("wbsearchentities", 200, salen(&[])),
                nada_en_dbpedia(),
            ])
        };
        let de = async |titulo: &str, original: Option<&str>, año: Option<u16>| {
            consta(&red(), titulo, original, año, Que::Pelicula)
                .await
                .expect("contestan")
        };
        let Consta::Es(d) = de("Nosferatu", None, Some(1922)).await else {
            panic!("es esa");
        };
        assert_eq!((d.nombre.as_str(), d.año), ("Nosferatu", Some(1922)));
        for (titulo, original, año) in [
            ("Nosferatu", None, Some(2031)),
            ("El conde de los Cárpatos", Some("Nosferatu"), Some(1922)),
        ] {
            let fin = de(titulo, original, año).await;
            assert!(
                matches!(&fin, Consta::Varias(v) if v.len() == 1 && v[0].año == Some(1922)),
                "{fin:?}"
            );
        }
    }

    #[test]
    fn se_leen_los_parrafos_que_hablan_de_lo_que_se_pregunta() {
        let entero = format!(
            "La fotosíntesis es un proceso {}\n\n== Historia ==\nEn el siglo XVIII {}\nEl oxígeno que se libera procede del agua {}",
            "de las plantas ".repeat(8),
            "se hicieron pruebas ".repeat(6),
            "y no del dióxido ".repeat(6)
        );
        let suyos = los_que_hablan_de(&entero, "oxígeno agua");
        assert_eq!(suyos.len(), 1);
        assert!(suyos[0].starts_with("El oxígeno"));
        assert_eq!(parrafos(&entero).count(), 3, "sin los títulos");
    }
}
