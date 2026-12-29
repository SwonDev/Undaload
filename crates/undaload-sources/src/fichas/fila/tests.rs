//! Con respuestas escritas a mano, salvo la última, que pregunta de verdad y solo se pasa a mano.

use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use serde_json::{Value, json};

use super::*;
use crate::net::transport::{Request, Response, TransportError};

/// Una Wikidata pequeña: contesta a lo que se le pregunta con sus fichas. Cuenta las preguntas; las que llevan `falla` contestan 500, y
/// las que llevan `lenta` no acaban nunca.
struct Red {
    fichas: Value,
    falla: &'static str,
    lenta: &'static str,
    preguntas: AtomicUsize,
}

const BUSCA: &str = "wbsearchentities";
const FICHAS: &str = "sitelinks";
const SAGAS: &str = "props=labels%7Cclaims&";
const RESUMEN: &str = "prop=extracts";

#[async_trait]
impl HttpTransport for Red {
    async fn get(&self, r: Request) -> Result<Response, TransportError> {
        self.preguntas.fetch_add(1, Ordering::Relaxed);
        if !self.lenta.is_empty() && r.url.contains(self.lenta) {
            std::future::pending::<()>().await;
        }
        let falla = !self.falla.is_empty() && r.url.contains(self.falla);
        let v = if falla {
            json!({})
        } else {
            self.contesta(&r.url)
        };
        Ok(Response {
            status: if falla { 500 } else { 200 },
            headers: Vec::new(),
            body: v.to_string().into_bytes(),
        })
    }
}

impl Red {
    fn contesta(&self, url: &str) -> Value {
        let campo = |cual: &str| {
            let (_, resto) = url.split_once(&format!("&{cual}="))?;
            Some(
                resto
                    .split('&')
                    .next()?
                    .replace("%20", " ")
                    .replace("%7C", "|"),
            )
        };
        let fichas = self.fichas.as_object().expect("fichas");
        if url.contains(BUSCA) {
            let que = campo("search").expect("qué").to_lowercase();
            let suyas = fichas.iter().filter(|(_, f)| {
                f["labels"]["es"]["value"]
                    .as_str()
                    .map(str::to_lowercase)
                    .as_ref()
                    == Some(&que)
            });
            let hay: Vec<Value> = suyas
                .map(|(q, f)| {
                    json!({"id": q, "label": f["labels"]["es"]["value"], "description": f["descriptions"]["es"]["value"]})
                })
                .collect();
            return json!({ "search": hay });
        }
        if let Some(ids) = campo("ids") {
            let suyas = ids
                .split('|')
                .filter_map(|q| Some((q.to_owned(), fichas.get(q)?.clone())));
            return json!({"entities": suyas.collect::<serde_json::Map<_, _>>()});
        }
        if url.contains("es.wikipedia.org") {
            return json!({"query": {"pages": {"1": {"title": "Metrópolis (película)", "extract": "Metrópolis es una película muda."}}}});
        }
        if url.contains("en.wikipedia.org") {
            return json!({"query": {"pages": {"1": {"title": "Mistborn", "extract": "Mistborn is a fantasy novel."}}}});
        }
        json!({"docs": []})
    }
}

fn de(ids: &[&str]) -> Value {
    let suyos = ids
        .iter()
        .map(|q| json!({"mainsnak": {"datavalue": {"value": {"id": q}}}, "rank": "normal"}));
    suyos.collect()
}

fn en(años: &[u16]) -> Value {
    let suyos = años.iter().map(|a| {
        json!({"mainsnak": {"datavalue": {"value": {"time": format!("+{a}-00-00T00:00:00Z")}}}, "rank": "normal"})
    });
    suyos.collect()
}

fn dura(cuanto: &str, unidad: &str) -> Value {
    json!([{"mainsnak": {"datavalue": {"value": {"amount": cuanto, "unit": format!("x/{unidad}")}}}, "rank": "normal"}])
}

fn ficha(nombre: &str, dato: &str, claims: Value) -> Value {
    json!({
        "labels": {"es": {"value": nombre}}, "descriptions": {"es": {"value": dato}}, "claims": claims,
    })
}

fn fichas() -> Value {
    let mut metropolis = ficha(
        "Metropolis",
        "película de 1927 dirigida por Fritz Lang",
        json!({
            "P31": de(&["Q11424"]), "P577": en(&[1928, 1927]), "P57": de(&["Q100"]), "P161": de(&["Q101", "Q102"]),
            "P179": de(&["Q103", "Q104"]), "P2047": dura("+153", "Q7727"),
        }),
    );
    metropolis["sitelinks"] = json!({"eswiki": {"title": "Metrópolis (película)"}});
    let mut imperio = ficha(
        "El imperio final",
        "novela de Brandon Sanderson",
        json!({
            "P31": de(&["Q7725634"]), "P577": en(&[2006]), "P50": de(&["Q105"]), "P407": de(&["Q106"]),
            "P179": de(&["Q107"]),
        }),
    );
    imperio["sitelinks"] = json!({"enwiki": {"title": "Mistborn"}});
    let nombre = |n: &str| ficha(n, "", json!({}));
    json!({
        "Q1": metropolis,
        "Q2": ficha("Nosferatu", "película de 1922", json!({"P31": de(&["Q11424"])})),
        "Q3": ficha("Nosferatu", "película de 2024", json!({"P31": de(&["Q11424"])})),
        "Q4": imperio,
        "Q5": ficha("El imperio final", "edición del libro de 2008", json!({"P31": de(&["Q3331189"]), "P50": de(&["Q105"])})),
        "Q6": ficha("Hades", "videojuego de 2020", json!({
            "P31": de(&["Q7889"]), "P577": en(&[2020, 2018]), "P178": de(&["Q108"]), "P400": de(&["Q109", "Q109", "Q110"]),
            "P407": de(&["Q106", "Q111"]), "P306": de(&["Q110"]),
        })),
        "Q7": ficha("Hades", "álbum de Melanie Martinez", json!({"P31": de(&["Q482994"])})),
        "Q8": ficha("Thriller", "álbum de Michael Jackson de 1982", json!({
            "P31": de(&["Q482994"]), "P175": de(&["Q112"]), "P2047": dura("+2539", "Q11574"),
        })),
        "Q9": ficha("Thriller", "canción de Michael Jackson", json!({"P31": de(&["Q134556"]), "P175": de(&["Q112"])})),
        "Q10": ficha("Thriller", "álbum de Lambchop", json!({"P31": de(&["Q482994"]), "P175": de(&["Q113"])})),
        "Q12": ficha("Pinta", "editor de imágenes", json!({"P31": de(&["Q999"]), "P306": de(&["Q110"])})),
        "Q100": nombre("Fritz Lang"),
        "Q101": nombre("Brigitte Helm"),
        "Q103": ficha("Las cien mejores", "", json!({"P31": de(&["Q13406463"])})),
        "Q105": nombre("Brandon Sanderson"),
        "Q106": nombre("inglés"),
        "Q107": ficha("Nacidos de la bruma", "", json!({"P31": de(&["Q1667921"])})),
        "Q108": nombre("Supergiant Games"),
        "Q109": nombre("Nintendo Switch"),
        "Q110": nombre("macOS"),
        "Q112": nombre("Michael Jackson"),
        "Q113": nombre("Lambchop"),
    })
}

fn red(falla: &'static str, lenta: &'static str) -> Red {
    Red {
        fichas: fichas(),
        falla,
        lenta,
        preguntas: AtomicUsize::new(0),
    }
}

fn obra(cosa: Cosa, titulo: &str, autor: Option<&str>, año: Option<u16>) -> DeLaLista {
    DeLaLista {
        titulo: titulo.to_owned(),
        autor: autor.map(str::to_owned),
        año,
        cosa,
    }
}

const PLAZO: Duration = Duration::from_secs(4);

fn es(s: &Sabido) -> &Detalle {
    match s {
        Sabido::Es(d) => d,
        otro => panic!("{otro:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn de_cada_clase_sale_lo_suyo_con_pocas_preguntas() {
    let red = red("", "");
    let obras = [
        obra(Cosa::Pelicula, "Metropolis", None, Some(1927)),
        obra(Cosa::Libro, "el imperio final", Some("B. Sanderson"), None),
        obra(Cosa::Juego, "Hades", None, None),
        obra(Cosa::Disco, "Thriller", Some("Michael Jackson"), Some(2008)),
        obra(Cosa::Pelicula, "Metropolis", None, Some(1927)),
    ];
    let hay = de_varias(&red, &obras, PLAZO).await;
    assert_eq!(hay[0], hay[4], "por la misma, una vez");
    // Una por título; y para todas, sus fichas, quien las firma, los nombres que citan, las sagas y un resumen en cada idioma. Lo que ya se
    // sabía de otra prueba no se pregunta.
    let preguntas = red.preguntas.load(Ordering::Relaxed);
    assert!((7..=10).contains(&preguntas), "{preguntas}");

    let peli = es(&hay[0]);
    assert_eq!((peli.año, peli.minutos), (Some(1927), Some(153)));
    assert_eq!(peli.direccion, ["Fritz Lang"]);
    assert_eq!(peli.reparto.len(), 1, "quien no tiene nombre no sale");
    assert_eq!(peli.saga, None, "una lista no es una saga");
    assert_eq!(peli.sinopsis, "Metrópolis es una película muda.");
    assert!(!peli.a_medias);

    let libro = es(&hay[1]);
    assert_eq!(libro.autores, ["Brandon Sanderson"]);
    assert_eq!(libro.saga.as_deref(), Some("Nacidos de la bruma"));
    assert_eq!(libro.idioma_original.as_deref(), Some("inglés"));
    assert_eq!(libro.sinopsis, "", "en inglés no se da por español");
    assert_eq!(libro.en_ingles, "Mistborn is a fantasy novel.");

    let juego = es(&hay[2]);
    assert_eq!(juego.plataformas, ["Nintendo Switch", "macOS"]);
    assert_eq!(juego.idioma_original, None, "está en varios");
    assert_eq!(juego.año, Some(2020));

    let disco = es(&hay[3]);
    assert_eq!(disco.id, "wd:Q8", "el disco, y no la canción");
    assert_eq!((disco.año, disco.minutos), (Some(1982), Some(43)));
}

/// Ningún dato puede ser de otra que se llama igual.
#[tokio::test(start_paused = true)]
async fn ante_la_duda_no_se_da_ninguna() {
    let obras = [
        obra(Cosa::Pelicula, "Nosferatu", None, None),
        obra(Cosa::Pelicula, "Metropolis", None, Some(2001)),
        obra(Cosa::Libro, "El imperio final", None, None),
        obra(Cosa::Libro, "El imperio final", Some("Brandon"), None),
        obra(Cosa::Disco, "Thriller", Some("Hoodini"), None),
        obra(Cosa::Programa, "Hades", None, None),
    ];
    let hay = de_varias(&red("", ""), &obras, PLAZO).await;
    for (o, suyo) in obras.iter().zip(&hay).take(5) {
        assert!(matches!(suyo, Sabido::Varias(_)), "{o:?}: {suyo:?}");
    }
    assert_eq!(hay[5], Sabido::NoConsta, "un juego no es un programa");
}

#[tokio::test(start_paused = true)]
async fn no_contestar_no_es_no_constar() {
    let obras = [
        obra(Cosa::Pelicula, "Metropolis", None, Some(1927)),
        obra(Cosa::Libro, "Zzyzx", Some("Nadie"), None),
    ];
    let hay = de_varias(&red("http", ""), &obras, PLAZO).await;
    assert_eq!(hay, [Sabido::SinMirar, Sabido::SinMirar]);
    // Se llama así y no se ha podido leer: tampoco es que no conste.
    let hay = de_varias(
        &red(FICHAS, ""),
        &[obra(Cosa::Juego, "Hades", None, None)],
        PLAZO,
    )
    .await;
    assert_eq!(hay, [Sabido::SinMirar]);

    // Sin una de las respuestas queda lo demás, y dice que está a medias.
    for (falla, lenta) in [(SAGAS, ""), (RESUMEN, ""), ("", SAGAS), ("", RESUMEN)] {
        let hay = de_varias(&red(falla, lenta), &obras[..1], PLAZO).await;
        let d = es(&hay[0]);
        assert_eq!((d.año, d.a_medias), (Some(1927), true), "{falla} {lenta}");
    }
}

/// Una serie que no sale con las demás se busca en TVmaze. Si no contesta, las que ya se saben no la esperan; ella sola, sí.
#[tokio::test(start_paused = true)]
async fn la_que_no_aparece_no_retrasa_a_las_demas() {
    let obras = [
        obra(Cosa::Pelicula, "Metropolis", None, Some(1927)),
        obra(Cosa::Serie, "Zzyzx", None, None),
    ];
    let red = red("", "tvmaze");
    let desde = tokio::time::Instant::now();
    let hay = de_varias(&red, &obras, PLAZO).await;
    assert_eq!(es(&hay[0]).minutos, Some(153));
    assert_eq!(hay[1], Sabido::SinMirar);
    assert!(desde.elapsed() < PLAZO, "{:?}", desde.elapsed());

    let desde = tokio::time::Instant::now();
    assert_eq!(
        de_varias(&red, &obras[1..], PLAZO).await,
        [Sabido::SinMirar]
    );
    assert!(desde.elapsed() >= PLAZO, "{:?}", desde.elapsed());
}

/// «GIMP» es un «programa de edición»: lo que dice que es un programa es que funciona en un sistema.
#[tokio::test(start_paused = true)]
async fn un_programa_se_conoce_por_donde_funciona() {
    let obras = [obra(Cosa::Programa, "Pinta", None, None)];
    let hay = de_varias(&red("", ""), &obras, PLAZO).await;
    assert_eq!(es(&hay[0]).plataformas, ["macOS"]);
}

/// La red de verdad, a su ritmo y sin decir qué programa pregunta. Así Wikimedia deja diez preguntas por minuto.
struct DeVerdad(crate::net::client::ReqwestTransport);

#[async_trait]
impl HttpTransport for DeVerdad {
    async fn get(&self, r: Request) -> Result<Response, TransportError> {
        let cabeceras = vec![
            ("User-Agent".to_owned(), "Mozilla/5.0".to_owned()),
            ("Accept".to_owned(), "application/json".to_owned()),
        ];
        let antes = std::time::Instant::now();
        let sale = self.0.get(Request::get(r.url.clone(), cabeceras)).await;
        let casa: String = r.url.chars().take(48).collect();
        let estado = sale.as_ref().map(|s| (s.status, s.body.len()));
        println!("{casa} {estado:?} {:?}", antes.elapsed());
        sale
    }
}

/// Pregunta a los servicios de verdad: `cargo test … en_vivo -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "usa la red"]
async fn en_vivo() {
    use crate::net::por_turno::{PorTurno, Turnos};
    let suya = crate::net::client::ReqwestTransport::new(Duration::from_secs(10), None);
    let red = PorTurno::nuevo(Arc::new(DeVerdad(suya)), Turnos::compartidos());
    let obras = [
        obra(Cosa::Serie, "Silo", None, Some(2023)),
        obra(
            Cosa::Libro,
            "El imperio final",
            Some("Brandon Sanderson"),
            None,
        ),
        obra(Cosa::Programa, "GIMP", None, None),
    ];
    let antes = std::time::Instant::now();
    let hay = de_varias(&red, &obras, Duration::from_secs(12)).await;
    println!("{:?}", antes.elapsed());
    for (o, s) in obras.iter().zip(&hay) {
        println!("{}: {s:#?}", o.titulo);
    }
    assert!(hay.iter().all(|s| matches!(s, Sabido::Es(_))));
}
