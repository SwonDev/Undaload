//! Las fichas, con respuestas escritas a mano: aquí no se toca la red.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::json;

use super::*;
use crate::net::transport::{Request, Response, TransportError};

/// Contesta según lo que lleve la dirección; a lo demás, que no está.
pub(super) struct Contesta(pub(super) Vec<(&'static str, u16, Value)>);

#[async_trait]
impl HttpTransport for Contesta {
    async fn get(&self, r: Request) -> Result<Response, TransportError> {
        let suya = self.0.iter().find(|(trozo, ..)| r.url.contains(trozo));
        let (status, body) = suya.map_or((404, Vec::new()), |(_, estado, v)| {
            (*estado, v.to_string().into_bytes())
        });
        Ok(Response {
            status,
            headers: Vec::new(),
            body,
        })
    }
}

fn episodio(temporada: u32, numero: u32, fecha: &str) -> Value {
    json!({"season": temporada, "number": numero, "airdate": fecha})
}

fn silo(episodios: &[Value]) -> Value {
    json!({
        "id": 7, "name": "Silo", "url": "https://www.tvmaze.com/shows/7/silo", "type": "Scripted",
        "language": "English", "status": "Running", "premiered": "2023-05-05",
        "genres": ["Drama", "Science-Fiction", "Raro"],
        "_embedded": {
            "episodes": episodios,
            "akas": [
                {"name": "El silo", "country": {"code": "ES"}},
                {"name": "Бункер", "country": {"code": "RU"}},
            ],
        },
    })
}

fn de_silo() -> Vec<(&'static str, u16, Value)> {
    vec![
        (
            "search/shows",
            200,
            json!([{"show": {"id": 7, "name": "Silo", "weight": 98}}]),
        ),
        (
            "shows/7?",
            200,
            silo(&[
                episodio(1, 2, "2023-05-05"),
                episodio(1, 1, "2023-05-05"),
                episodio(2, 1, "2024-11-15"),
                json!({"season": 2, "number": null, "airdate": "2024-12-01"}),
            ]),
        ),
    ]
}

#[test]
fn de_una_serie_acabada_se_dice_de_cuando_a_cuando_fue() {
    let que_es = |estado: &str, ultimo: &str| {
        let mut cuerpo = silo(&[episodio(1, 1, "2023-05-05"), episodio(2, 1, ultimo)]);
        cuerpo["status"] = json!(estado);
        let (serie, _) = super::serie(&cuerpo.to_string()).expect("es una serie");
        let ficha = Ficha {
            serie: Some(serie),
            ..Ficha::default()
        };
        ficha.que_es(Familia::Serie, None)
    };
    let dicho = que_es("Ended", "2025-11-15");
    assert_eq!(dicho, "Serie de televisión · 2023-2025 · 2 temporadas");
    let el_mismo = que_es("Ended", "2023-11-15");
    assert_eq!(el_mismo, "Serie de televisión · 2023 · 2 temporadas");
    let sigue = que_es("Running", "2025-11-15");
    assert_eq!(sigue, "Serie de televisión · desde 2023 · 2 temporadas");
}

/// Lo que no es un título no se da por uno, en ningún idioma. Con otro número que el suyo, sí dice algo.
#[test]
fn los_episodios_traen_su_titulo_si_lo_tienen() {
    let casos = [
        ("Freedom Day", "Freedom Day"),
        ("Episode 2", ""),
        ("Capítulo 3", ""),
        ("Episode #1.4", ""),
        ("第5話", ""),
        ("TBA", ""),
        ("Episode 131", "Episode 131"),
        ("Episodes", "Episodes"),
        ("222", "222"),
        ("Chapter 10: The Passenger", "Chapter 10: The Passenger"),
        (" - ", ""),
        ("012", "012"),
        ("○△□", "○△□"),
    ];
    let episodios: Vec<Value> = casos
        .iter()
        .zip(1..)
        .map(|((nombre, _), n)| {
            json!({"season": 1, "number": n, "airdate": "2023-05-05", "name": nombre})
        })
        .chain([episodio(1, 14, "2023-05-05")])
        .collect();
    let (serie, _) = super::serie(&silo(&episodios).to_string()).expect("es una serie");
    let titulos: Vec<&str> = serie.temporadas[0]
        .episodios
        .iter()
        .map(|e| e.titulo.as_str())
        .collect();
    // Sin nota ni duración no se inventan.
    assert_eq!((serie.nota, serie.minutos), (None, None));
    let esperados: Vec<&str> = casos.iter().map(|(_, e)| *e).chain([""]).collect();
    assert_eq!(titulos, esperados);
}

#[tokio::test]
async fn una_serie_trae_sus_temporadas_en_orden_y_sus_nombres_de_aqui() {
    let mut red = de_silo();
    red.push(("wbsearchentities", 200, json!({"search": []})));
    let f = averiguar(&Contesta(red), "silo", None, LoDe::NoConsta)
        .await
        .expect("contestan");
    let serie = f.serie.expect("es una serie");
    let cuantos: Vec<(u32, usize)> = serie
        .temporadas
        .iter()
        .map(|t| (t.numero, t.episodios.len()))
        .collect();
    // El especial sin número no cuenta como episodio.
    assert_eq!(cuantos, [(1, 2), (2, 1)]);
    assert_eq!(serie.temporadas[0].episodios[0].numero, 1);
    assert_eq!(serie.generos, ["Drama", "Ciencia ficción"]);
    assert_eq!(f.nombres, ["El silo"], "el ruso no ayuda a buscar aquí");
    assert!(!f.a_medias);
}

#[tokio::test]
async fn si_una_ficha_no_contesta_se_dice_que_esta_a_medias() {
    let mut red = de_silo();
    red.push(("wbsearchentities", 429, json!({})));
    let f = averiguar(&Contesta(red), "silo", None, LoDe::NoConsta)
        .await
        .expect("la otra contesta");
    assert!(f.serie.is_some(), "lo que llega se aprovecha");
    assert!(f.a_medias);
    let guardada = serde_json::to_string(&f).expect("se escribe");
    assert!(!guardada.contains("a_medias"));
}

/// Un servidor de este Mac que hace de Wikidata y pide esperar una hora. Cuenta las veces que se le pregunta.
struct Harta {
    puerto: u16,
    a_wikidata: Arc<std::sync::atomic::AtomicUsize>,
}

impl Harta {
    async fn nueva() -> Self {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await;
        let escucha = escucha.expect("puerto");
        let puerto = escucha.local_addr().expect("dirección").port();
        let a_wikidata = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let suyas = a_wikidata.clone();
        tokio::spawn(async move {
            while let Ok((mut conexion, _)) = escucha.accept().await {
                let mut leido = vec![0; 8192];
                let n = conexion.read(&mut leido).await.unwrap_or(0);
                let de_wikidata = String::from_utf8_lossy(&leido[..n]).contains("wikidata.org");
                let dice = if de_wikidata {
                    suyas.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 3600\r\nContent-Length: 0\r\n\r\n"
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]"
                };
                let _ = conexion.write_all(dice.as_bytes()).await;
                let _ = conexion.shutdown().await;
            }
        });
        Self { puerto, a_wikidata }
    }
}

#[async_trait]
impl HttpTransport for Harta {
    async fn get(&self, r: Request) -> Result<Response, TransportError> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mal = |e: std::io::Error| TransportError::Other(e.to_string());
        let conexion = tokio::net::TcpStream::connect(("127.0.0.1", self.puerto)).await;
        let mut conexion = conexion.map_err(mal)?;
        let pide = format!("GET {} HTTP/1.1\r\n\r\n", r.url);
        conexion.write_all(pide.as_bytes()).await.map_err(mal)?;
        let mut dice = String::new();
        conexion.read_to_string(&mut dice).await.map_err(mal)?;
        let (cabeza, cuerpo) = dice.split_once("\r\n\r\n").expect("es HTTP");
        let mut lineas = cabeza.lines();
        let estado = lineas.next().and_then(|l| l.split(' ').nth(1));
        let cabeceras = lineas.filter_map(|l| l.split_once(": "));
        Ok(Response {
            status: estado.expect("lo dice").parse().expect("es un número"),
            headers: cabeceras
                .map(|(a, b)| (a.to_owned(), b.to_owned()))
                .collect(),
            body: cuerpo.as_bytes().to_vec(),
        })
    }
}

/// Quien busca mucho no puede hartar a nadie: si piden calma, se les pregunta una vez, lo demás sigue sin ellos y al momento, y se
/// sabe cuándo volver.
#[tokio::test]
async fn si_piden_una_hora_de_calma_no_se_insiste() {
    let red = Harta::nueva().await;
    let veces = red.a_wikidata.clone();
    let turnos = Arc::new(crate::net::Turnos::default());
    let puerta = crate::net::PorTurno::nuevo(Arc::new(red), turnos.clone());
    let antes = std::time::Instant::now();
    for nombre in [
        "metropolis",
        "nosferatu",
        "sintel",
        "dracula",
        "frankenstein",
    ] {
        let f = averiguar(&puerta, nombre, None, LoDe::NoConsta).await;
        // No se da por sabido que no conste: está a medias, y se pedirá más tarde.
        assert!(f.expect("la otra contesta").a_medias, "{nombre}");
    }
    assert_eq!(veces.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(
        antes.elapsed() < std::time::Duration::from_secs(20),
        "{:?}",
        antes.elapsed()
    );
    let falta = turnos.falta(WIKIDATA);
    assert!(falta > std::time::Duration::from_secs(3500), "{falta:?}");
    assert!(
        turnos.falta("https://openlibrary.org/search.json") < std::time::Duration::from_secs(1)
    );
}

/// Contesta como la otra, pero Wikidata no acaba nunca.
struct SinWikidata(Contesta);

#[async_trait]
impl HttpTransport for SinWikidata {
    async fn get(&self, r: Request) -> Result<Response, TransportError> {
        if r.url.contains("wikidata.org") {
            std::future::pending::<()>().await;
        }
        self.0.get(r).await
    }
}

/// Lo que se vio con «One Punch Man» el 28-12-2026: Wikidata estaba ocupada, se acababa el plazo de las dos y se decía «No
/// consta cuántas hay», con las temporadas ya contestadas por TVmaze.
#[tokio::test(start_paused = true)]
async fn si_una_no_acaba_no_se_pierde_lo_que_ha_dicho_la_otra() {
    let antes = tokio::time::Instant::now();
    let f = averiguar(
        &SinWikidata(Contesta(de_silo())),
        "silo",
        None,
        LoDe::NoConsta,
    )
    .await
    .expect("la otra contesta");
    assert_eq!(f.serie.expect("sus temporadas").temporadas.len(), 2);
    assert!(f.a_medias, "lo de Wikidata se completa después");
    // Quien la pide espera doce segundos.
    assert!(antes.elapsed() < std::time::Duration::from_secs(12));
}

#[tokio::test]
async fn si_no_contesta_ninguna_es_un_fallo_y_una_frase_larga_no_se_pregunta() {
    assert!(
        averiguar(&Contesta(Vec::new()), "silo", None, LoDe::NoConsta)
            .await
            .is_err()
    );
    let frase = "quiero algo para ver esta noche con mis padres en el sofá";
    let f = averiguar(&Contesta(Vec::new()), frase, None, LoDe::NoConsta).await;
    assert!(!f.expect("ni se intenta").sirve());
}

#[test]
fn las_temporadas_que_son_años_se_cuentan_de_corrido() {
    let ficha = silo(&[
        episodio(2003, 1, "2003-01-08"),
        episodio(2002, 1, "2002-10-03"),
        episodio(2002, 2, "2002-10-10"),
    ]);
    let (serie, _) = serie(&ficha.to_string()).expect("se lee");
    assert!(serie.corrida);
    assert_eq!(serie.temporadas.len(), 1);
    let fechas: Vec<&str> = serie.temporadas[0]
        .episodios
        .iter()
        .map(|e| e.fecha.as_str())
        .collect();
    assert_eq!(fechas, ["2002-10-03", "2002-10-10", "2003-01-08"]);
}

#[test]
fn una_ficha_rara_no_cuela_nada() {
    assert!(serie("<html>").is_err());
    let otra = json!({"name": "Silo", "url": "https://ejemplo.org/shows/7"});
    assert!(serie(&otra.to_string()).is_err());
    assert!(lecturas(&json!({"error": {"code": "cirrussearch-too-busy"}}).to_string()).is_err());
    let cuerpo = json!({"search": [
        {"id": "Q1|Q2", "label": "Silo", "description": "serie de televisión"},
        {"id": "Q42", "label": "Si\u{202e}lo\n", "description": "serie de televisión"},
        {"id": "Q43", "label": "Silo", "description": ""},
    ]});
    let leidas = lecturas(&cuerpo.to_string()).expect("se lee");
    assert_eq!(leidas.len(), 1);
    assert_eq!(leidas[0].nombre, "Silo");
    assert_eq!(
        (leidas[0].id.as_str(), leidas[0].tipo),
        ("Q42", Tipo::Serie)
    );
}

#[test]
fn cada_disco_en_su_sitio_y_los_libros_con_mas_de_una_edicion() {
    let cuerpo = json!({"release-groups": [
        {"id": "a", "title": "Animals", "first-release-date": "1977-01-21", "secondary-types": []},
        {"id": "b", "title": "Pulse", "first-release-date": "1995", "secondary-types": ["Live"]},
        {"id": "c", "title": "Echoes", "secondary-types": ["Compilation"]},
        {"id": "d", "title": "Entrevista", "secondary-types": ["Interview"]},
    ]});
    let clases: Vec<(Clase, Option<u16>)> = discos(&cuerpo.to_string())
        .expect("se lee")
        .iter()
        .map(|o| (o.clase, o.año))
        .collect();
    assert_eq!(
        clases,
        [
            (Clase::Discos, Some(1977)),
            (Clase::Directos, Some(1995)),
            (Clase::Recopilatorios, None)
        ]
    );
    let cuerpo = json!({"docs": [
        {"key": "/works/OL1W", "title": "Elantris", "first_publish_year": 2005, "edition_count": 40},
        {"key": "/works/OL2W", "title": "Estudio de Elantris", "edition_count": 1},
    ]});
    assert_eq!(libros(&cuerpo.to_string()).expect("se lee").len(), 1);
}

#[test]
fn un_apodo_corto_no_sirve_para_buscar_salvo_que_sea_casi_el_nombre() {
    let v = json!({"entities": {"Q1": {
        "labels": {"es": {"value": "Dune"}},
        "aliases": {"es": [{"value": "Duna"}, {"value": "GOT"}, {"value": "Peach"}, {"value": "Crónicas de Dune"}]},
        "descriptions": {"es": {"value": "película de 1984"}},
    }}});
    let (_, nombres, _) = nombres_de(&v).remove(0);
    assert_eq!(nombres, ["Dune", "Duna", "Crónicas de Dune"]);
}

fn lectura(id: &str, nombre: &str, tambien: Option<&str>, dato: &str) -> Lectura {
    Lectura {
        id: id.to_owned(),
        tipo: Tipo::de(dato),
        nombre: nombre.to_owned(),
        dato: dato.to_owned(),
        tambien: tambien.map(str::to_owned),
    }
}

#[test]
fn de_alguien_se_sabe_lo_que_hace() {
    for (dato, tipo) in [
        ("actor estadounidense", Tipo::Cine),
        ("ilusionista y cineasta francés (1861–1938)", Tipo::Cine),
        ("actor, cómico, compositor y director británico", Tipo::Cine),
        ("American film director", Tipo::Cine),
        ("compositor y pianista español", Tipo::Artista),
        ("director de orquesta y compositor", Tipo::Artista),
        ("director de orquesta", Tipo::Otra),
        ("escritora inglesa (1797-1851)", Tipo::Autoria),
        ("banda de rock", Tipo::Artista),
        (
            "película muda de 1903 dirigida por un actor",
            Tipo::Pelicula,
        ),
        ("1912 film by Broncho Billy Anderson", Tipo::Pelicula),
        ("personaje de un cómic", Tipo::Otra),
        ("apellido", Tipo::Otra),
    ] {
        assert_eq!(Tipo::de(dato), tipo, "{dato}");
    }
}

/// Lo que contesta Wikidata de verdad, el 27 de diciembre de 2026.
#[test]
fn se_sabe_cuando_se_habla_de_una_persona() {
    let granados = [
        lectura("Q29014572", "Granados", None, "apellido"),
        lectura(
            "Q611941",
            "Granados",
            None,
            "Municipio de Baja Verapaz, en Guatemala",
        ),
        lectura(
            "Q294225",
            "Enrique Granados",
            Some("Granados"),
            "compositor y pianista español",
        ),
    ];
    let anderson = [lectura(
        "Q946745",
        "Broncho Billy Anderson",
        Some("Gilbert M. Anderson"),
        "actor estadounidense",
    )];
    let keaton = [
        lectura(
            "Q103949",
            "Buster Keaton",
            None,
            "actor y cómico estadounidense (1895–1966)",
        ),
        lectura("Q65124083", "Buster Keaton", None, "2019 album by Miyagi"),
        lectura(
            "Q2928788",
            "Buster Keaton Rides Again",
            None,
            "película de 1965",
        ),
    ];
    let shelley = [
        lectura(
            "Q47152",
            "Mary Shelley",
            None,
            "escritora inglesa (1797-1851)",
        ),
        lectura(
            "Q23707684",
            "Mary Shelley",
            None,
            "película de 2017 dirigida por Haifaa al-Mansour",
        ),
    ];
    let chaplin = [
        lectura(
            "Q882",
            "Charlie Chaplin",
            Some("Chaplin"),
            "actor y cómico británico",
        ),
        lectura(
            "Q1",
            "Chaplin",
            None,
            "película de 1992 dirigida por Richard Attenborough",
        ),
    ];
    let quien = |consulta: &str, halladas: &[Lectura], categoria, lo_de| {
        la_persona(consulta, halladas, categoria, lo_de)
            .map(|(tipo, l)| (tipo, l.map(|l| l.id.clone()).unwrap_or_default()))
    };
    let es = |tipo, id: &str| Some((tipo, id.to_owned()));
    let nada = LoDe::NoConsta;
    // «Kind of Blue» es un disco, y también un grupo que casi nadie conoce. «Metallica» es el grupo, aunque el disco fuera
    // delante.
    let azul = [
        lectura("Q283221", "Kind of Blue", None, "álbum de Miles Davis"),
        lectura("Q1741708", "Kind of Blue", None, "band that plays pop rock"),
    ];
    let metal = [
        lectura("Q211695", "Metallica", None, "álbum de Metallica"),
        lectura("Q15920", "Metallica", None, "banda de thrash metal"),
    ];
    for categoria in [None, Some(Category::Music)] {
        assert_eq!(quien("kind of blue", &azul, categoria, nada), None);
        assert_eq!(
            quien("metallica", &metal, categoria, nada),
            es(Tipo::Artista, "Q15920")
        );
    }
    assert_eq!(quien("lo", &granados, None, LoDe::Alguien), None);
    assert_eq!(
        quien("granados", &granados, None, LoDe::Alguien),
        es(Tipo::Artista, "Q294225")
    );
    assert_eq!(
        quien("granados", &granados, None, nada),
        None,
        "es un pueblo"
    );
    assert_eq!(
        quien("gilbert m. anderson", &anderson, None, nada),
        es(Tipo::Cine, "Q946745")
    );
    assert_eq!(
        quien("buster keaton", &keaton, None, nada),
        es(Tipo::Cine, "Q103949")
    );
    let peliculas = LoDe::QuienHace(Tipo::Cine);
    assert_eq!(
        quien("buster keaton", &keaton, None, peliculas),
        es(Tipo::Cine, "Q103949")
    );
    assert_eq!(
        quien("mary shelley", &shelley, None, nada),
        es(Tipo::Autoria, "Q47152")
    );
    // No hay nadie de cine que se llame así: es ella, que escribe.
    assert_eq!(
        quien("mary shelley", &shelley, None, peliculas),
        es(Tipo::Autoria, "Q47152")
    );
    // En Películas, «Mary Shelley» es la película.
    assert_eq!(
        quien("mary shelley", &shelley, Some(Category::Movies), nada),
        None
    );
    assert_eq!(quien("chaplin", &chaplin, None, nada), None);
    assert_eq!(
        quien("chaplin", &chaplin, None, LoDe::Alguien),
        es(Tipo::Cine, "Q882")
    );
}

#[tokio::test]
async fn de_quien_hace_cine_se_saben_sus_peliculas() {
    let pelicula = |es: Option<&str>, en: &str, dato: &str| {
        let rotulo = |t: &str| json!({"value": t});
        let mut suya = json!({
            "labels": {"en": rotulo(en)}, "aliases": {}, "descriptions": {"es": rotulo(dato)}
        });
        if let Some(es) = es {
            suya["labels"]["es"] = rotulo(es);
        }
        suya
    };
    let halladas = |ids: &[&str]| {
        let suyas: Vec<Value> = ids.iter().map(|i| json!({"title": i})).collect();
        json!({"query": {"search": suyas}})
    };
    let robo = pelicula(
        Some("Asalto y robo de un tren"),
        "The Great Train Robbery",
        "película muda de 1903",
    );
    let red = Contesta(vec![
        (
            "wbsearchentities",
            200,
            json!({"search": [{
                "id": "Q946745", "label": "Broncho Billy Anderson", "description": "actor estadounidense",
                "match": {"type": "alias", "text": "Gilbert M. Anderson"},
            }]}),
        ),
        (
            "P57%3DQ946745%7CP161%3DQ946745",
            200,
            halladas(&["Q1", "Q2", "Q3"]),
        ),
        (
            "wbgetentities",
            200,
            json!({"entities": {
                "Q1": robo,
                "Q2": pelicula(None, "Western Girls", "1912 film by Broncho Billy Anderson"),
                "Q3": pelicula(None, "Sin año", "película muda"),
            }}),
        ),
        ("search/shows", 200, json!([])),
    ]);
    let f = averiguar(&red, "Gilbert M. Anderson", None, LoDe::NoConsta)
        .await
        .expect("contestan");
    assert_eq!(f.nombre, "Broncho Billy Anderson");
    assert_eq!(f.nombres, ["Gilbert M. Anderson"]);
    assert!(f.de_cine() && !f.a_medias);
    let suyas: Vec<(&str, Option<&str>, Option<u16>)> = f
        .obras
        .iter()
        .map(|o| (o.nombre.as_str(), o.fuera.as_deref(), o.año))
        .collect();
    assert_eq!(
        suyas,
        [
            ("Western Girls", None, Some(1912)),
            (
                "Asalto y robo de un tren",
                Some("The Great Train Robbery"),
                Some(1903)
            ),
        ]
    );
}

/// «Con el mismo nombre hay serie de animación», debajo de una que lo es: sin decir de cuándo ni de quién no se dice nada.
#[test]
fn otra_del_mismo_tipo_solo_se_nombra_si_algo_la_distingue() {
    let con = |dato: &str| {
        let ficha = Ficha {
            nombre: "One-Punch Man".to_owned(),
            lecturas: vec![
                lectura(
                    "Q1",
                    "One-Punch Man",
                    None,
                    "Japanese anime television series",
                ),
                lectura("Q2", "One-Punch Man", None, dato),
            ],
            ..Ficha::default()
        };
        ficha.otras_lecturas(Familia::Serie)
    };
    assert!(con("anime television series").is_empty());
    assert_eq!(con("2030 anime television series").len(), 1);
    assert_eq!(con("2027 film").len(), 1);
}
