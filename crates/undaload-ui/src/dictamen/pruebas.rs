use undaload_sources::fichas::Lectura;

use super::*;
use crate::escenas::resultado;

fn ficha(lecturas: &[(Tipo, &str, &str)]) -> Ficha {
    Ficha {
        nombre: lecturas[0].1.to_owned(),
        lecturas: lecturas
            .iter()
            .enumerate()
            .map(|(i, (tipo, nombre, dato))| Lectura {
                id: format!("Q{i}"),
                tipo: *tipo,
                nombre: (*nombre).to_owned(),
                dato: (*dato).to_owned(),
                tambien: None,
            })
            .collect(),
        ..Ficha::default()
    }
}

/// Lo que se decide al pedir `dicho`, si el modelo entiende que se llama `nombre`.
fn decidir(dicho: &str, nombre: &str, ficha: Option<&Ficha>, lista: &[Resultado]) -> Dictamen {
    let senas = senas::leer(dicho).sin_lo_del_nombre(nombre);
    let filtros = Filtros {
        idioma: senas.idioma.map(str::to_owned),
        resolucion: senas.lineas,
        max_bytes: senas.max_bytes,
        extension: senas.extension.map(str::to_owned),
        ..Filtros::default()
    };
    let pedido = Pedido {
        nombre,
        nombres: &[],
        senas: &senas,
        filtros: &filtros,
        ficha,
        autores: &[],
        fuente: None,
        falta_alguna: false,
        sin_saber: false,
    };
    dictaminar(&pedido, lista)
}

fn peli(titulo: &str) -> Resultado {
    resultado(titulo, SourceKind::DE_MUESTRA, Category::Movies, 2, 40)
}

fn libro(titulo: &str, fuente: SourceKind) -> Resultado {
    let mut r = resultado(titulo, fuente, Category::Libros, 1, 5);
    r.hit.descarga_directa = Some("https://ejemplo.org/a.epub".to_owned());
    r
}

fn elegida(d: &Dictamen) -> &str {
    match d {
        Dictamen::Es { cual, .. } => &cual.hit.title,
        otro => panic!("{otro:?}"),
    }
}

#[test]
fn lo_que_choca_con_lo_pedido_no_se_da_por_bueno() {
    let lista = [
        peli("Nosferatu (2024) 1080p"),
        peli("Nosferatu 720p"),
        peli("Nosferatu (1922) 1080p"),
    ];
    let d = decidir("nosferatu, la del 22", "nosferatu", None, &lista);
    // «La del 22» también es 2022, y a ninguna le va; la de 1922 sí.
    assert_eq!(elegida(&d), "Nosferatu (1922) 1080p");
    let d = decidir(
        "nosferatu, la versión de 1931",
        "nosferatu",
        None,
        &lista[..1],
    );
    assert!(
        matches!(&d, Dictamen::NoEsta { casi: Some((r, Que::Año)) } if r.hit.title.contains("2024")),
        "{d:?}"
    );
    // Lo que calla no se da por bueno, y se dice qué calla.
    let d = decidir("nosferatu de 1922", "nosferatu", None, &lista[1..2]);
    assert!(
        matches!(&d, Dictamen::Quiza { calla, .. } if calla == &[Que::Año]),
        "{d:?}"
    );
    assert!(d.frase("nosferatu", "").contains("no dice de qué año es"));
}

#[test]
fn una_segunda_parte_no_es_la_primera_ni_al_reves() {
    let lista = [peli("Sintel (2010) 1080p")];
    let nada = Dictamen::NoEsta { casi: None };
    assert_eq!(decidir("quiero sintel 2", "sintel 2", None, &lista), nada);
    assert_eq!(
        decidir("sintel", "sintel", None, &[peli("Sintel 2 (2030)")]),
        nada
    );
    assert_eq!(
        elegida(&decidir("sintel", "sintel", None, &lista)),
        "Sintel (2010) 1080p"
    );
}

/// Un nombre alternativo no puede quitarle el número al que se pide.
#[test]
fn llamarse_sin_su_numero_no_es_otra_manera_de_llamarse() {
    assert!(le_falta_un_numero("Sintel", "Sintel 2"));
    assert!(le_falta_un_numero("Rocky", "Rocky IV"));
    assert!(!le_falta_un_numero("Sintel", "Sintel: el making of"));
    assert!(!le_falta_un_numero("Rocky IV", "Rocky 4"));
}

#[test]
fn si_se_llaman_igual_un_libro_y_una_pelicula_se_pregunta_una_sola_cosa() {
    let f = ficha(&[
        (
            Tipo::Libro,
            "El fantasma de la ópera",
            "novela de Gaston Leroux",
        ),
        (
            Tipo::Pelicula,
            "El fantasma de la ópera",
            "película de 1925",
        ),
    ]);
    let lista = [
        peli("El fantasma de la ópera (1925)"),
        libro(
            "El fantasma de la ópera - Gaston Leroux",
            SourceKind::Gutenberg,
        ),
    ];
    let nombre = "El fantasma de la ópera";
    let Dictamen::Duda { opciones } = decidir("el fantasma de la ópera", nombre, Some(&f), &lista)
    else {
        panic!("hay que preguntar");
    };
    assert_eq!(
        opciones,
        [
            format!("{nombre}, el libro"),
            format!("{nombre}, la película")
        ]
    );
    // Lo que se pulsa ya lo deja claro, y si solo hay de una no hay nada que preguntar.
    let d = decidir(&opciones[0], nombre, Some(&f), &lista);
    assert!(elegida(&d).contains("Leroux"));
    let d = decidir("el fantasma de la ópera", nombre, Some(&f), &lista[..1]);
    assert!(elegida(&d).contains("1925"));
}

#[test]
fn un_programa_es_para_este_mac_si_no_se_dice_otra_cosa() {
    let app = |t: &str| resultado(t, SourceKind::FossTorrents, Category::Programas, 1, 9);
    let lista = [app("Audacity 3.7 Windows"), app("Audacity 3.7 macOS")];
    assert_eq!(
        elegida(&decidir("audacity", "audacity", None, &lista)),
        "Audacity 3.7 macOS"
    );
    // Uno que calla no se adelanta al que dice que va aquí.
    let callada = [app("Audacity 3.7"), app("Audacity 3.7 macOS")];
    let d = decidir("audacity", "audacity", None, &callada);
    assert_eq!(elegida(&d), "Audacity 3.7 macOS");
    let d = decidir("audacity para windows", "audacity", None, &lista);
    assert_eq!(elegida(&d), "Audacity 3.7 Windows");
    let d = decidir("audacity", "audacity", None, &lista[..1]);
    assert!(
        matches!(
            d,
            Dictamen::NoEsta {
                casi: Some((_, Que::Sistema))
            }
        ),
        "{d:?}"
    );
    let d = decidir("audacity 9.5", "audacity", None, &lista);
    assert!(
        matches!(
            d,
            Dictamen::NoEsta {
                casi: Some((_, Que::Version))
            }
        ),
        "{d:?}"
    );
}

#[test]
fn un_sistema_se_llama_como_se_llama_aunque_lleve_su_version_en_medio() {
    let titulo = "Linux Mint 27 (Adrien) - Cinnamon (amd64)";
    assert_eq!(sin_parentesis_ni_numeros(titulo), "linuxmintcinnamon");
    assert_eq!(
        sin_parentesis_ni_numeros("Linux Mint 27 (Adrien) - Xfce (amd64)"),
        "linuxmintxfce"
    );
}

/// Quien la hizo, si consta, ya dice cuál de las dos es.
#[test]
fn decir_de_quien_es_evita_la_pregunta() {
    let nombre = "El maquinista de la general";
    let f = ficha(&[
        (Tipo::Libro, nombre, "libro de William Pittenger"),
        (
            Tipo::Pelicula,
            nombre,
            "película de 1926 dirigida por Buster Keaton",
        ),
    ]);
    let lista = [
        libro("El maquinista de la general", SourceKind::Gutenberg),
        peli("El maquinista de la general (1926)"),
    ];
    let d = decidir(
        "el maquinista de la general de buster keaton",
        nombre,
        Some(&f),
        &lista,
    );
    assert_eq!(elegida(&d), "El maquinista de la general (1926)");
    let d = decidir("el maquinista de la general", nombre, Some(&f), &lista);
    assert!(matches!(d, Dictamen::Duda { .. }), "{d:?}");
}

/// Si ninguna cumple, se dice; preguntar «¿el libro o la serie?» no lleva a nada.
#[test]
fn no_se_pregunta_entre_dos_que_no_valen() {
    let f = ficha(&[
        (Tipo::Libro, "La Regenta", "novela de Leopoldo Alas"),
        (Tipo::Serie, "La Regenta", "serie de televisión de 1995"),
    ]);
    let mut serie = peli("La Regenta");
    serie.hit.category = Category::Tv;
    let lista = [libro("La Regenta", SourceKind::Gutenberg), serie];
    let d = decidir("la regenta en japonés", "la regenta", Some(&f), &lista);
    assert!(
        !matches!(d, Dictamen::Es { .. } | Dictamen::Duda { .. }),
        "{d:?}"
    );
}

#[test]
fn el_nombre_puede_venir_con_quien_lo_firma_en_cualquier_idioma() {
    let d = decidir(
        "我想要鲁迅的《呐喊》",
        "呐喊 鲁迅",
        None,
        &[libro("呐喊", SourceKind::InternetArchive)],
    );
    assert_eq!(elegida(&d), "呐喊");
}

#[test]
fn lo_ultimo_es_lo_mas_reciente() {
    let app = |t: &str| resultado(t, SourceKind::FossTorrents, Category::Programas, 1, 9);
    let lista = [
        app("Blender 4.2.0 macOS"),
        app("Blender 5.3.1 macOS"),
        app("Blender 5.1.0 macOS"),
    ];
    let d = decidir("la última versión de blender", "blender", None, &lista);
    assert_eq!(elegida(&d), "Blender 5.3.1 macOS");
    assert!(
        d.frase("blender", "").contains("lo más reciente"),
        "{}",
        d.frase("blender", "")
    );
}

#[test]
fn lo_que_nadie_comparte_o_no_es_de_fiar_no_se_propone() {
    let mut sola = peli("Sintel (2010)");
    sola.hit.seeders = Some(0);
    let mut rara = peli("Sintel (2010) 4K");
    rara.aviso = Some(undaload_engines::ed2k::Aviso::Falso);
    assert_eq!(
        decidir("sintel", "sintel", None, &[sola, rara]),
        Dictamen::NoEsta { casi: None }
    );
}

/// Quien sale en ella no la firma: con un grupo que se llama igual, se pregunta en vez de dar una canción por la película.
#[test]
fn citar_a_quien_sale_no_decide_entre_un_grupo_y_una_pelicula() {
    let f = ficha(&[
        (Tipo::Artista, "Charade", "grupo de rock"),
        (
            Tipo::Pelicula,
            "Charade",
            "película de 1963 dirigida por Stanley Donen",
        ),
    ]);
    let mut cancion = peli("Charade");
    cancion.hit.category = Category::Music;
    let lista = [cancion, peli("Charade (1963) 1080p")];
    let d = decidir("charada, la de Cary Grant", "Charade", Some(&f), &lista);
    assert!(matches!(d, Dictamen::Duda { .. }), "{d:?}");
    // Quien la dirige sí consta.
    let d = decidir("charada, la de Stanley Donen", "Charade", Some(&f), &lista);
    assert_eq!(elegida(&d), "Charade (1963) 1080p");
}

/// Un programa subido por cualquiera sin decir para qué ordenador es puede ser hasta el código de hace treinta años.
#[test]
fn de_un_programa_se_avisa_si_no_dice_para_que_ordenador_es() {
    let programa = |titulo: &str| {
        resultado(
            titulo,
            SourceKind::InternetArchive,
            Category::Programas,
            0,
            5,
        )
    };
    let d = decidir("un gimp", "gimp", None, &[programa("gimp-0_99_23_tar[1]")]);
    assert!(!matches!(d, Dictamen::Es { .. }), "{d:?}");
    let d = decidir(
        "un gimp",
        "gimp",
        None,
        &[programa("gimp-0_99_23_tar[1]"), programa("GIMP 3.2 macOS")],
    );
    assert_eq!(elegida(&d), "GIMP 3.2 macOS");
}

/// Las fichas públicas dejan muy pocas preguntas por minuto: sin ellas tampoco se elige por la persona.
#[test]
fn sin_fichas_se_pregunta_si_han_llegado_el_libro_y_la_pelicula() {
    let mut libro = peli("The Time Machine");
    libro.hit.category = Category::Libros;
    let lista = [peli("The Time Machine (1960) 1080p"), libro];
    let senas = senas::leer("the time machine");
    let filtros = Filtros::default();
    let pedido = |sin_saber, senas| Pedido {
        nombre: "The Time Machine",
        nombres: &[],
        senas,
        filtros: &filtros,
        ficha: None,
        autores: &[],
        fuente: None,
        falta_alguna: false,
        sin_saber,
    };
    let d = dictaminar(&pedido(true, &senas), &lista);
    let Dictamen::Duda { opciones } = &d else {
        panic!("{d:?}");
    };
    assert_eq!(opciones.len(), 2, "{opciones:?}");
    // Con una sola no hay duda, y si se ha dicho cuál, tampoco.
    let d = dictaminar(&pedido(true, &senas), &lista[..1]);
    assert!(matches!(d, Dictamen::Es { .. }), "{d:?}");
    let dicho = senas::leer("la película the time machine");
    let d = dictaminar(&pedido(true, &dicho), &lista);
    assert!(matches!(d, Dictamen::Es { .. }), "{d:?}");
    // Si las fichas dicen que no hay nada con ese nombre, lo que ha llegado manda.
    let d = dictaminar(&pedido(false, &senas), &lista);
    assert!(!matches!(d, Dictamen::Duda { .. }), "{d:?}");
}

/// Si está en la lista es que la persona lo ve ahí, y decir que no está sería mentira.
#[test]
fn lo_de_adultos_que_se_ve_en_la_lista_tambien_se_encuentra() {
    let mut suya = peli("Una noche larga (2019) 1080p");
    suya.hit.category = Category::Adult;
    let d = decidir("una noche larga", "una noche larga", None, &[suya]);
    assert!(!matches!(d, Dictamen::NoEsta { casi: None }), "{d:?}");
}

/// Lo que pasó con «El fantasma de la ópera, la de 1925»: la primera era su tráiler.
#[test]
fn un_trailer_no_es_la_pelicula() {
    let lista = [
        peli("The Phantom Of The Opera (1925) - Original Trailer (Colored)"),
        peli("The.Phantom.of.the.Opera.1925.1080p.BluRay.x265"),
    ];
    let d = decidir(
        "the phantom of the opera, 1925",
        "The Phantom of the Opera",
        None,
        &lista,
    );
    assert!(elegida(&d).ends_with("x265"), "{d:?}");
    let d = decidir(
        "the phantom of the opera, 1925",
        "The Phantom of the Opera",
        None,
        &lista[..1],
    );
    assert!(
        !matches!(d, Dictamen::Es { .. } | Dictamen::Quiza { .. }),
        "{d:?}"
    );
}

/// «下载中文版»: «小王子» está en chino aunque no lo diga, y «El principito» no.
#[test]
fn un_libro_titulado_en_chino_esta_en_chino() {
    let vale = |titulo: &str, dicho: &str| {
        crate::hallado::cumple_lo_dicho(&libro(titulo, SourceKind::Gutenberg), dicho)
    };
    for dicho in ["下载中文版", "descarga el libro «小王子» en chino"] {
        assert!(vale("小王子", dicho), "{dicho}");
        assert!(!vale("El principito (Spanish)", dicho), "{dicho}");
    }
}
