use serde_json::json;

use super::super::pruebas::Contesta;
use super::*;

fn candidata(id: &str, nombre: &str, año: Option<u16>) -> Candidata {
    Candidata {
        id: id.into(),
        nombre: nombre.into(),
        dato: String::new(),
        año,
    }
}

/// El año decide aquí, y sin él no se elige por la persona.
#[test]
fn entre_las_que_se_llaman_igual_elige_el_ano_o_se_pregunta() {
    let dunes = [
        candidata("wd:Q1", "Dune", Some(1984)),
        candidata("wd:Q2", "Dune", Some(2021)),
        candidata("wd:Q3", "Dune: Part Two", Some(2024)),
    ];
    assert_eq!(
        elegir(&dunes, "dune", Some(2021), Que::Pelicula),
        Elegida::Una("wd:Q2".into())
    );
    assert_eq!(
        elegir(&dunes, "Dune", Some(1985), Que::Pelicula),
        Elegida::Una("wd:Q1".into())
    );
    assert_eq!(
        elegir(&dunes, "Dune", Some(2000), Que::Pelicula),
        Elegida::Ninguna
    );
    assert!(
        matches!(elegir(&dunes, "Dune", None, Que::Pelicula), Elegida::Varias(v) if v.len() == 2)
    );
    assert_eq!(
        elegir(&dunes, "Arrakis", None, Que::Pelicula),
        Elegida::Ninguna
    );
    let nosferatus = [
        candidata("wd:Q4", "Nosferatu", Some(2024)),
        candidata("wd:Q5", "Nosferatu, una sinfonía del horror", Some(1922)),
    ];
    assert!(
        matches!(elegir(&nosferatus, "nosferatu", None, Que::Pelicula), Elegida::Varias(v) if v.len() == 2)
    );
    let una = [candidata("wd:Q9", "Metrópolis", None)];
    assert_eq!(
        elegir(&una, "metropolis", Some(1927), Que::Pelicula),
        Elegida::Una("wd:Q9".into())
    );
}

#[tokio::test]
async fn de_una_serie_salen_sus_episodios_y_de_que_va_en_espanol() {
    let red = Contesta(vec![
        (
            "/search/shows",
            200,
            json!([{"show": {"id": 7, "name": "Silo", "premiered": "2023-05-05", "weight": 99,
                "webChannel": {"name": "Apple TV"}}}]),
        ),
        (
            "/shows/7?",
            200,
            json!({"id": 7, "name": "Silo", "url": "https://www.tvmaze.com/shows/7/silo", "premiered": "2023-05-05",
                "status": "Running", "type": "Scripted", "genres": ["Drama", "Science-Fiction", "Raro"],
                "rating": {"average": 8.1}, "averageRuntime": 50, "externals": {"imdb": "tt14688458"},
                "_embedded": {
                    "episodes": [{"season": 1, "number": 1, "airdate": "2023-05-05"},
                        {"season": 1, "number": 2, "airdate": "2023-05-05"}],
                    "cast": [{"person": {"name": "Rebecca Ferguson"}, "character": {"name": "Juliette"}}]}}),
        ),
        (
            "wbsearchentities",
            200,
            json!({"search": [{"id": "Q55", "label": "Silo", "description": "serie de televisión de 2023"}]}),
        ),
        (
            "props=labels%7Caliases",
            200,
            json!({"entities": {"Q55": {"labels": {"es": {"value": "Silo"}},
                "descriptions": {"es": {"value": "serie de televisión de 2023"}},
                "sitelinks": {"eswiki": {"title": "Silo (serie de televisión)"}}}}}),
        ),
        (
            "prop=extracts",
            200,
            json!({"query": {"pages": {"1": {"extract": "Silo es una serie.\nVa de un silo."}}}}),
        ),
    ]);
    let hallada = averiguar(&red, "silo", Some(2023), Que::Serie)
        .await
        .unwrap();
    let Hallada::Una(d) = hallada else {
        panic!("{hallada:?}");
    };
    assert_eq!(
        (d.nombre.as_str(), d.año, d.nota),
        ("Silo", Some(2023), Some(8.1))
    );
    assert_eq!(d.generos, ["Drama", "Ciencia ficción"]);
    assert_eq!(d.sinopsis, "Silo es una serie. Va de un silo.");
    assert_eq!(d.reparto[0].papel.as_deref(), Some("Juliette"));
    assert_eq!(d.serie.unwrap().temporadas[0].episodios.len(), 2);
    let fuentes: Vec<&str> = d.fuentes.iter().map(|f| f.nombre.as_str()).collect();
    assert_eq!(
        fuentes,
        ["Wikipedia", "TVmaze", "Wikidata"],
        "se nombran todas"
    );
    assert!(!d.a_medias);
}

/// El idioma principal, y la saga solo si lo es: Wikidata apunta también listas y catálogos en el mismo sitio.
#[tokio::test]
async fn el_idioma_es_el_principal_y_una_lista_no_es_una_saga() {
    let a = |id: &str, rango: &str| json!({"rank": rango, "mainsnak": {"datavalue": {"value": {"id": id}}}});
    let de = |series: Value, saga: Value| {
        Contesta(vec![
            (
                "props=labels%7Caliases",
                200,
                json!({"entities": {"Q7": {"labels": {"es": {"value": "Una película"}},
                    "descriptions": {"es": {"value": "película de 2001"}},
                    "claims": {"P364": [a("Q2914733", "normal"), a("Q1860", "preferred")], "P179": series}}}}),
            ),
            ("props=labels%7Cclaims", 200, json!({"entities": saga})),
            (
                "props=labels&",
                200,
                json!({"entities": {"Q1860": {"labels": {"es": {"value": "inglés"}}},
                    "Q2914733": {"labels": {"es": {"value": "dothraki"}}}}}),
            ),
        ])
    };
    let una = |nombre: &str, clase: &str| json!({"labels": {"es": {"value": nombre}}, "claims": {"P31": [a(clase, "normal")]}});
    let lee = async |red: Contesta| {
        por_id(&red, "wd:Q7", Que::Pelicula)
            .await
            .expect("la ficha")
    };

    // La lista de la BBC va delante, y la buena, detrás.
    let red = de(
        json!([a("Q26705935", "normal"), a("Q216930", "normal")]),
        json!({"Q26705935": una("lista de las cien mejores", "Q13406463"), "Q216930": una("Harry Potter", "Q24856")}),
    );
    let d = lee(red).await;
    assert_eq!(d.idioma_original.as_deref(), Some("inglés"));
    assert_eq!(d.saga.as_deref(), Some("Harry Potter"));
    assert!(!d.a_medias);

    let red = de(
        json!([a("Q104830727", "normal")]),
        json!({"Q104830727": una("Catálogo del estudio", "Q56884562")}),
    );
    assert_eq!(lee(red).await.saga, None, "un catálogo no es una saga");
    // Sin nada que mirar no se pregunta, y lo guardado antes se sigue leyendo.
    let d = lee(de(json!([]), json!("no se pide"))).await;
    assert_eq!((d.saga, d.a_medias), (None, false));
    let viejo: Detalle = serde_json::from_str(r#"{"nombre":"Una película"}"#).expect("se lee");
    assert_eq!((viejo.idioma_original, viejo.saga), (None, None));
}

#[tokio::test]
async fn el_argumento_de_una_serie_es_de_la_del_mismo_ano_y_trae_su_pagina() {
    let red = |año: &str, pagina: Value| {
        let dato = format!("serie de televisión de {año}");
        Contesta(vec![
            (
                "wbsearchentities",
                200,
                json!({"search": [{"id": "Q55", "label": "Silo", "description": dato}]}),
            ),
            (
                "props=labels%7Caliases",
                200,
                json!({"entities": {"Q55": {"labels": {"es": {"value": "Silo"}},
                    "descriptions": {"es": {"value": dato}}, "sitelinks": pagina}}}),
            ),
            (
                "prop=extracts",
                200,
                json!({"query": {"pages": {"1": {"extract": "Va de un silo."}}}}),
            ),
        ])
    };
    let suya = json!({"eswiki": {"title": "Silo (serie)"}});
    let (texto, url) = argumento(&red("2023", suya.clone()), "Silo", Some(2023))
        .await
        .expect("contestan")
        .expect("lo tiene");
    assert_eq!(texto, "Va de un silo.");
    assert!(
        url.starts_with("https://es.wikipedia.org/wiki/Silo_"),
        "{url}"
    );
    let de_otra = argumento(&red("1981", suya), "Silo", Some(2023)).await;
    assert_eq!(de_otra, Ok(None), "se llama igual y es otra");
    let sin_pagina = argumento(&red("2023", json!({})), "Silo", Some(2023)).await;
    assert_eq!(sin_pagina, Ok(None));
    let callada = Contesta(Vec::new());
    assert!(argumento(&callada, "Silo", Some(2023)).await.is_err());
}

#[tokio::test]
async fn de_una_descripcion_salen_los_articulos_que_casan() {
    let red = Contesta(vec![(
        "en.wikipedia.org/w/api.php",
        200,
        json!({"query": {"search": [{"title": "In Bruges"}, {"title": ""}, {"title": "Pulp Fiction"}]}}),
    )]);
    let salen = que_obra(&red, " film two hitmen Bruges ").await;
    assert_eq!(
        salen,
        Ok(vec!["In Bruges".to_owned(), "Pulp Fiction".to_owned()])
    );
    assert!(que_obra(&Contesta(Vec::new()), "film").await.is_err());
}

#[test]
fn el_genero_se_dice_corto_y_la_sinopsis_acaba_en_una_frase() {
    assert_eq!(
        genero_claro("película de ciencia ficción"),
        "Ciencia ficción"
    );
    assert_eq!(
        genero_claro("cine expresionista alemán"),
        "Expresionista alemán"
    );
    let larga = recortar(&"Una frase que se repite. ".repeat(80));
    assert!(larga.ends_with("repite.") && larga.chars().count() <= SINOPSIS);
}

/// Si no contestan ni Wikidata ni la Wikipedia, de una película se sabe lo de `DBpedia`, y queda a medias para otro día.
#[tokio::test]
async fn sin_wikidata_una_pelicula_sale_de_dbpedia() {
    let de_dbpedia: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/dbpedia_busca.json"))
            .expect("es JSON");
    let red = Contesta(vec![
        ("lookup.dbpedia.org", 200, de_dbpedia),
        ("wikidata.org", 500, json!({})),
        ("wikipedia.org", 500, json!({})),
    ]);
    let hallada = averiguar(&red, "El laberinto del fauno", Some(2006), Que::Pelicula).await;
    let Ok(Hallada::Una(d)) = hallada else {
        panic!("{hallada:?}");
    };
    assert_eq!(d.nombre, "El laberinto del fauno");
    assert_eq!(d.otros, ["Pan's Labyrinth"]);
    assert_eq!((d.año, d.a_medias), (Some(2006), true));
    assert_eq!(d.direccion, ["Guillermo del Toro"]);
    assert!(d.sinopsis.is_empty(), "en inglés no se da por sinopsis");
    assert!(d.en_ingles.contains("dark fantasy"));
    assert_eq!(d.fuentes[0].nombre, "DBpedia");
    // De otro año, o sin saber de cuál es, no se dice nada: sigue sin saberse.
    for año in [Some(1990), None] {
        let duda = averiguar(&red, "El laberinto del fauno", año, Que::Pelicula).await;
        assert!(duda.is_err(), "{duda:?}");
    }
    // Y con todas caídas, tampoco se inventa.
    let nadie = Contesta(vec![("", 500, json!({}))]);
    assert!(
        averiguar(&nadie, "Nosferatu", Some(1922), Que::Pelicula)
            .await
            .is_err()
    );
}

/// Con las fichas de verdad: obras de dominio público y una serie conocida.
#[tokio::test]
#[ignore = "en vivo: pregunta a TVmaze, Wikidata y Wikipedia"]
async fn en_vivo_se_encuentran() {
    let red = crate::net::client::ReqwestTransport::new(std::time::Duration::from_secs(12), None);
    for (titulo, año, que) in [
        ("Metropolis", Some(1927), Que::Pelicula),
        ("El laberinto del fauno", Some(2006), Que::Pelicula),
        ("Nosferatu", None, Que::Pelicula),
        ("Silo", None, Que::Serie),
        ("Aquí no hay quien viva", None, Que::Serie),
    ] {
        let hallada = averiguar(&red, titulo, año, que).await;
        println!("\n== {titulo} {año:?}\n{hallada:#?}");
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

/// Quien guarda «Doctor Strange (Doctor Extraño)» le pone sus dos nombres, y así no se llama ninguna ficha.
#[test]
fn de_un_titulo_con_sus_dos_nombres_se_prueba_cada_uno() {
    let dos = Some(["Doctor Strange", "Doctor Extraño"]);
    assert_eq!(dos_nombres("Doctor Strange (Doctor Extraño)"), dos);
    for uno in ["Doctor Strange", "Blade Runner (2049)", "(REC)", "Algo ()"] {
        assert_eq!(dos_nombres(uno), None, "{uno}");
    }
}

/// De cada dato se sabe quién lo ha dado, y ninguno consta dos veces.
#[tokio::test]
async fn cada_dato_dice_de_donde_sale() {
    let red = Contesta(vec![
        ("wbsearchentities", 500, json!({})),
        (
            "tvmaze.com/shows/7?",
            200,
            json!({
                "id": 7, "name": "Silo", "url": "https://www.tvmaze.com/shows/7/silo", "type": "Scripted",
                "status": "Running", "premiered": "2023-05-05", "genres": ["Drama"], "rating": {"average": 8.0},
                "_embedded": {"episodes": [{"season": 1, "number": 1, "airdate": "2023-05-05"}], "akas": [], "cast": []},
            }),
        ),
    ]);
    let d = por_id(&red, "tvmaze:7", Que::Serie)
        .await
        .expect("la serie");
    assert_eq!(d.fuentes.len(), 1);
    let suya = &d.fuentes[0];
    assert_eq!((suya.nombre.as_str(), suya.cuando), ("TVmaze", 0));
    assert_eq!(suya.que, d.puestos());
    assert!(suya.que.contains(&Dato::Episodios) && suya.que.contains(&Dato::Fecha));
    assert!(!suya.que.contains(&Dato::DeQueVa), "eso no lo ha contado");
    // Lo que se guardó antes de apuntarlo se sigue leyendo.
    let viejo =
        r#"{"nombre":"Silo","fuentes":[{"nombre":"TVmaze","url":"https://www.tvmaze.com/"}]}"#;
    let viejo: Detalle = serde_json::from_str(viejo).expect("se lee");
    assert_eq!(
        (viejo.fuentes[0].que.len(), viejo.fuentes[0].cuando),
        (0, 0)
    );
}
