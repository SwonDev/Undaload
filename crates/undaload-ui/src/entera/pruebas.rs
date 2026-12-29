//! De lo que contestan las fuentes a lo que se enseña y se puede pulsar.

use undaload_sources::fichas::Ficha;

use super::*;
use crate::escenas::ESCENAS;

fn escena(nombre: &str) -> State {
    let mut s = State::default();
    ESCENAS
        .iter()
        .find(|(n, _)| *n == nombre)
        .unwrap_or_else(|| panic!("no hay escena {nombre}"))
        .1(&mut s);
    s
}

fn obra(s: &State) -> Arc<ObraEntera> {
    s.entera.clone().expect("hay obra")
}

fn temporada(obra: &ObraEntera, n: u32) -> &Temporada {
    obra.temporadas()
        .find(|t| t.numero == n)
        .expect("está la temporada")
}

fn titulos(obra: &ObraEntera, plan: &Plan) -> Vec<String> {
    plan.copias
        .iter()
        .map(|i| obra.copias[*i].hit.title.clone())
        .collect()
}

/// Lo que pasó: de mil filas se enseñaba una, un pódcast, porque era la única que decía estar en español.
#[test]
fn pedir_un_idioma_no_deja_una_sola_fila() {
    let mut s = escena("obra-serie");
    s.entera = None;
    s.reordenar();
    let mejores = s.mejores();
    assert!(mejores.len() >= 4, "solo {}", mejores.len());
    assert!(
        mejores.iter().all(|r| !r.hit.title.contains("Reboot")),
        "el pódcast sigue delante"
    );
}

#[test]
fn castellano_latino_y_espanol_no_son_lo_mismo() {
    let primero = |frase: &str, codigo| lenguas_pedidas(frase, codigo);
    assert!(!primero("one punch en castellano", Some("es")).contains(&Lengua::Latino));
    assert!(!primero("one punch latino", Some("es")).contains(&Lengua::Castellano));
    let espanol = primero("one punch español", Some("es"));
    assert!(espanol.contains(&Lengua::Castellano) && espanol.contains(&Lengua::Latino));
    assert_eq!(primero("naruto", None), []);
    let s = escena("obra-serie");
    let obra = obra(&s);
    assert_eq!(
        temporada(&obra, 1).lenguas(),
        [Lengua::Castellano, Lengua::Latino, Lengua::DobleAudio]
    );
}

#[test]
fn el_idioma_se_separa_de_lo_que_se_busca() {
    for (escrito, queda) in [
        ("one punch español", Some("one punch")),
        ("breaking bad en castellano", Some("breaking bad")),
        ("silo español latino", Some("silo")),
        ("curso de español", None),
        ("aprender español", None),
        ("diccionario castellano", None),
        ("español", None),
        ("recetas de cocina española", None),
        ("metropolis", None),
    ] {
        let dado = sin_idioma(escrito).map(|(t, _)| t);
        assert_eq!(dado.as_deref(), queda, "{escrito}");
    }
    assert_eq!(
        solo_nombre("libros de brandon sanderson"),
        "brandon sanderson"
    );
    assert_eq!(solo_nombre("silo temporada 2"), "silo");
}

#[test]
fn bajar_la_temporada_pide_solo_la_mejor_combinacion() {
    let s = escena("obra-serie");
    let (obra, vista, nada) = (obra(&s), Vista::default(), Mio::default());
    let primera = obra
        .plan(temporada(&obra, 1), &vista, &nada)
        .expect("hay plan");
    assert_eq!(
        titulos(&obra, &primera),
        ["One Punch Man Temporada 1 Completa [BDRip 1080p][Castellano-Japonés]"]
    );
    // De la segunda hay siete sueltos en castellano: se piden esos, y se dice qué falta.
    let segunda = obra
        .plan(temporada(&obra, 2), &vista, &nada)
        .expect("hay plan");
    assert_eq!(segunda.copias.len(), 7);
    assert_eq!(segunda.faltan, [6, 7, 10, 11, 12]);
    assert_eq!(tramos(segunda.faltan.iter().copied()), "6, 7 y 10 a 12");
    // Mirando solo el latino, de la segunda no hay nada que bajar.
    let latino = Vista {
        solo: Some(Lengua::Latino),
        ..Vista::default()
    };
    assert_eq!(obra.plan(temporada(&obra, 2), &latino, &nada), None);
}

#[test]
fn lo_que_ya_se_tiene_no_se_vuelve_a_pedir() {
    let s = escena("obra-lo-mio");
    let obra = obra(&s);
    let mio = lo_mio(&s, &obra);
    assert_eq!(mio.tengo[&1].len(), 12);
    assert_eq!(mio.tengo[&2], BTreeSet::from([1]));
    assert_eq!(mio.de_camino[&2], BTreeSet::from([2]));
    let vista = Vista::default();
    assert_eq!(obra.plan(temporada(&obra, 1), &vista, &mio), None);
    let segunda = obra
        .plan(temporada(&obra, 2), &vista, &mio)
        .expect("faltan");
    assert_eq!(segunda.consigue, BTreeSet::from([3, 4, 5, 8, 9]));
}

#[test]
fn los_pasos_son_los_que_vienen_al_caso() {
    let mut s = escena("obra-serie");
    crate::cobertura::con_una_web(&mut s, Some(undaload_sources::Category::Tv));
    let serie = pasos(&s, &obra(&s));
    assert_eq!(serie[0], Paso::BajarTemporada(1));
    assert!(
        serie.iter().any(|p| matches!(p, Paso::Seguir(_))),
        "{serie:?}"
    );
    assert!(serie.contains(&Paso::Solo(Lengua::Castellano)));
    let s = escena("obra-artista");
    let discos = pasos(&s, &obra(&s));
    assert!(
        matches!(&discos[0], Paso::BajarFila(b, _) if b == "Discos"),
        "{discos:?}"
    );
    assert!(!discos.iter().any(|p| matches!(p, Paso::Seguir(_))));
}

#[test]
fn quedarse_con_un_idioma_y_volver() {
    let mut s = escena("obra-serie");
    let una = obra(&s);
    hacer(
        &mut s,
        &una,
        &Paso::Solo(Lengua::Castellano),
        &mut rune::Tx::default(),
    );
    assert_eq!(s.enteras.de(1).solo, Some(Lengua::Castellano));
    assert!(pasos(&s, &una).contains(&Paso::Todos));
    hacer(&mut s, &una, &Paso::Todos, &mut rune::Tx::default());
    assert_eq!(s.enteras.de(1).solo, None);
}

#[test]
fn sin_datos_publicos_no_se_promete_nada() {
    let s = escena("obra-sin-ficha");
    let obra = obra(&s);
    assert!(obra.temporadas().all(|t| t.emitidos.is_none()));
    assert!(
        obra.temporadas()
            .all(|t| t.hay(Lengua::DobleAudio) != Some(entera::Hay::Completa))
    );
    assert_eq!(obra.segun, None);
}

#[test]
fn lo_de_adultos_no_se_ordena_por_obra_ni_se_pregunta_por_ello() {
    assert!(!va_por_obra(Some(Category::Adult), "lo que sea"));
    assert!(!va_por_obra(None, "algo porno"));
    assert!(va_por_obra(None, "one punch"));
    let s = State {
        categoria: Some(Category::Adult),
        ..State::default()
    };
    assert!(!fichas::pedir(&s, 1, "lo que sea"));
}

#[test]
fn apagado_o_sin_nombre_no_se_pregunta_a_nadie() {
    let mut s = State::default();
    s.preferencias.datos_publicos = false;
    assert!(!fichas::pedir(&s, 1, "one punch"));
    s.preferencias.datos_publicos = true;
    assert!(!fichas::pedir(&s, 1, "  "));
}

#[test]
fn la_ficha_de_otra_busqueda_no_cambia_esta() {
    let mut s = escena("obra-serie");
    let antes = obra(&s);
    fichas::recibir(&mut s, 99, Some(Arc::new(Ficha::default())));
    assert_eq!(obra(&s), antes);
}

/// Mil resultados, con los títulos ya leídos como llegan de las fuentes.
#[test]
fn mil_resultados_no_paran_la_ventana() {
    let mut s = escena("obra-mil");
    assert!(obra(&s).copias.len() > 900, "{}", obra(&s).copias.len());
    let mut mejor = std::time::Duration::MAX;
    for _ in 0..5 {
        let antes = std::time::Instant::now();
        s.reordenar();
        mejor = mejor.min(antes.elapsed());
    }
    println!("mil resultados: {mejor:?}");
    let tope = if cfg!(debug_assertions) { 600 } else { 50 };
    assert!(mejor.as_millis() < tope, "tarda {mejor:?}");
}

/// Lo que contesta Wikidata a «Kind of Blue», y lo que daba «Tommy» si fuera un libro, un disco y una película.
fn se_llaman_igual(nombre: &str, datos: &[(Tipo, &str)]) -> Ficha {
    let lecturas =
        datos
            .iter()
            .enumerate()
            .map(|(i, (tipo, dato))| undaload_sources::fichas::Lectura {
                id: format!("Q{}", i + 1),
                tipo: *tipo,
                nombre: nombre.to_owned(),
                dato: (*dato).to_owned(),
                tambien: None,
            });
    Ficha {
        nombre: nombre.to_owned(),
        lecturas: lecturas.collect(),
        ..Ficha::default()
    }
}

fn buscada(dicho: &str, consulta: &str, ficha: &Ficha, filas: Vec<Resultado>) -> ObraEntera {
    use undaload_brain::assistant::{SearchPlan, plan};
    let suyo = SearchPlan {
        query: consulta.to_owned(),
        language: None,
        quality: None,
        max_size_gb: None,
        ..plan(consulta)
    };
    let p = crate::encontrar::pedido(&suyo, dicho);
    let mut b = Busqueda {
        id: 1,
        texto: p.nombre.clone(),
        categoria: p.senas.clase,
        pedido: Some(Arc::new(p)),
        ..Busqueda::default()
    };
    b.ficha = Some(Arc::new(ficha.sin_quien_no_es(&la_pedida(&b))));
    montar(&b, filas, None).expect("se ordena")
}

fn copia(titulo: &str, categoria: Category) -> Resultado {
    crate::escenas::resultado(titulo, SourceKind::InternetArchive, categoria, 1, 40)
}

#[test]
fn la_ficha_es_de_la_obra_que_se_pide_en_los_tres_idiomas() {
    let azul = se_llaman_igual(
        "Kind of Blue",
        &[
            (Tipo::Disco, "álbum de Miles Davis"),
            (Tipo::Artista, "band that plays pop rock"),
            (Tipo::Disco, "álbum de TQ"),
            (
                Tipo::Libro,
                "Libro de Juan Carlos Garay Acevedo (autor) publicado en 2024",
            ),
        ],
    );
    let tommy = se_llaman_igual(
        "Tommy",
        &[
            (Tipo::Disco, "álbum de The Who"),
            (Tipo::Pelicula, "película de 1975 dirigida por Ken Russell"),
            (Tipo::Libro, "novela de Ana Rios"),
            (Tipo::Pelicula, "película de 2015 dirigida por Tarik Saleh"),
        ],
    );
    let (musica, cine, libros) = (Category::Music, Category::Movies, Category::Libros);
    for (dicho, consulta, ficha, copias, que_es) in [
        (
            "el disco kind of blue, de miles davis. en flac si puede ser",
            "Kind of Blue",
            &azul,
            ("Miles Davis - Kind Of Blue (2009) [FLAC]", musica),
            "Álbum de Miles Davis",
        ),
        (
            "the album Kind of Blue by Miles Davis",
            "Kind of Blue",
            &azul,
            ("Miles Davis - Kind Of Blue (2009) [FLAC]", musica),
            "Álbum de Miles Davis",
        ),
        (
            "下载迈尔斯·戴维斯的专辑 Kind of Blue",
            "Kind of Blue",
            &azul,
            ("Miles Davis - Kind Of Blue (2009) [FLAC]", musica),
            "Álbum de Miles Davis",
        ),
        (
            "la película Tommy, de 1975",
            "Tommy 1975",
            &tommy,
            ("Tommy (1975) 1080p", cine),
            "Película de 1975 dirigida por Ken Russell",
        ),
        (
            "the movie Tommy from 1975",
            "Tommy 1975",
            &tommy,
            ("Tommy (1975) 1080p", cine),
            "Película de 1975 dirigida por Ken Russell",
        ),
        (
            "电影 Tommy 1975",
            "Tommy 1975",
            &tommy,
            ("Tommy (1975) 1080p", cine),
            "Película de 1975 dirigida por Ken Russell",
        ),
        (
            "el libro Tommy, de Ana Rios",
            "Tommy",
            &tommy,
            ("Ana Rios - Tommy.epub", libros),
            "Novela de Ana Rios",
        ),
        (
            "the book Tommy by Ana Rios",
            "Tommy",
            &tommy,
            ("Ana Rios - Tommy.epub", libros),
            "Novela de Ana Rios",
        ),
        // Nadie que se llame así ha escrito ninguno: se dice lo que se ve, y no lo que es de otra.
        (
            "el libro Tommy, de Galdós",
            "Tommy",
            &tommy,
            ("Galdós - Tommy.epub", libros),
            "Libro",
        ),
    ] {
        let filas = vec![copia(copias.0, copias.1)];
        let o = buscada(dicho, consulta, ficha, filas);
        assert_eq!(o.orden.que_es, que_es, "{dicho}");
        assert!(o.orden.otras.is_empty(), "{dicho}: {:?}", o.orden.otras);
        let suya = o.segun.as_ref().map(|(_, url)| url.as_str());
        let ajena = que_es == "Libro";
        assert_eq!(suya.is_none(), ajena, "{dicho}: {suya:?}");
    }
}

/// Lo que se vio: en su fila, «Miles Davis - Kind Of Blue (2009)»; al pedirlo, «Miles Davis - Kin…697524922 REM] 88».
#[test]
fn el_mismo_nombre_en_la_fila_al_pedirlo_y_en_descargas() {
    let mut s = escena("asistente-obra-mismo-nombre");
    let obra = obra(&s);
    let (bloque, fila) = obra
        .orden
        .bloques
        .iter()
        .find_map(|b| match &b.cuerpo {
            Cuerpo::Filas(f) => Some((b.clase, f.first()?)),
            Cuerpo::Temporada(_) => None,
        })
        .expect("hay discos");
    assert_eq!(bloque, Clase::Discos);
    let una = obra.copias[fila.copias[0]].clone();
    let dicho = con_su_año(fila);
    assert_eq!(dicho, "Ana Rios - Marea Alta (2009)");
    assert_eq!(crate::obra::de_tarjeta(&s, &una), dicho);
    assert_eq!(crate::obra::de_resultado(&una), dicho, "también suelta");
    runtime::pedir_resultado(&mut s, &una, None);
    let alta = &s.altas[&una.clave()];
    let en_el_recibo = alta.recibo.as_ref().and_then(|r| r.tarjeta.clone());
    assert_eq!(
        (alta.titulo.as_str(), en_el_recibo.as_deref()),
        (&*dicho, Some(&*dicho))
    );
}

/// «The Wall», dentro de los discos de Pink Floyd, no dice de quién es.
#[test]
fn una_fila_se_llama_fuera_como_dentro() {
    let s = escena("obra-artista");
    let obra = obra(&s);
    let grupo = &obra.orden.titulo;
    let filas = obra.orden.bloques.iter().filter_map(|b| match &b.cuerpo {
        Cuerpo::Filas(f) if b.clase == Clase::Discos => Some(f),
        _ => None,
    });
    let mut vistas = 0;
    for f in filas.flatten().filter(|f| f.partes.is_empty()) {
        let copia = &obra.copias[f.copias[0]];
        let fuera = crate::obra::de_tarjeta(&s, copia);
        assert!(fuera.ends_with(&con_su_año(f)), "{fuera}");
        assert!(fuera.contains(grupo.as_str()), "{fuera}");
        vistas += 1;
    }
    assert!(vistas > 0, "hay discos");
}

/// «No consta cuántas hay» es que se ha preguntado y no lo dicen. Que la ficha no haya llegado no es eso.
#[test]
fn que_la_ficha_no_haya_llegado_no_es_que_no_conste() {
    let mut s = escena("obra-sin-ficha");
    assert!(!obra(&s).sin_ficha);
    let b = s.busqueda.as_mut().expect("hay búsqueda");
    b.no_consta = true;
    s.reordenar();
    assert!(obra(&s).sin_ficha);
}
