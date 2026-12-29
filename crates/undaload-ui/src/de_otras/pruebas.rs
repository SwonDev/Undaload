use undaload_engines::store::Store;

use super::*;

fn dichos(l: &Lote) -> Vec<String> {
    l.renglones().into_iter().map(|r| r.dicho).collect()
}

fn mirada(obra_de: &str, segundo: f64, cuando: i64) -> Mirada {
    let ruta = Path::new(obra_de);
    Mirada {
        obra: identificar(ruta).obra("x"),
        ruta: obra_de.to_owned(),
        segundo,
        duracion: Some(5_000.0),
        cuando,
        ..Mirada::default()
    }
}

#[test]
fn antes_de_traerlo_se_dice_cuanto_y_de_que() {
    let tuyo = de_muestra(&State::default());
    let [iina, trakt, calibre] = &tuyo.lotes[..] else {
        panic!("tres apps")
    };
    assert_eq!(dichos(iina), ["4 que dejaste a medias, por donde ibas"]);
    let cuales = &iina.renglones()[0].cuales;
    assert!(
        cuales.starts_with("Silo · T1 · E3, Metropolis (1927), "),
        "{cuales}"
    );
    assert!(cuales.ends_with(" y 1 más"), "{cuales}");
    // Decía «vuelve», y no a hacer qué: ahora dice que se añada la carpeta y se traigan otra vez.
    let se_queda = iina.se_queda().expect("algo se queda");
    assert!(
        se_queda.contains("Hay 2 cosas que no se sabe de qué archivo son")
            && se_queda.contains("vuelve a traerlas"),
        "{se_queda}"
    );
    assert_eq!(dichos(trakt), ["9 que ya has visto"]);
    assert_eq!(
        dichos(calibre),
        ["3 subrayados de 2 libros", "Por dónde ibas en un libro"]
    );
}

#[test]
fn lo_de_aqui_no_se_pisa_y_al_quitarlo_vuelve_lo_que_habia() {
    let mut s = State::default();
    // De Metropolis se iba aquí por más adelante, y hace menos; de Nosferatu, hace mucho.
    let nueva = mirada("/a/Metropolis (1927).mkv", 4_000.0, 1_766_900_000);
    let vieja = mirada("/a/Nosferatu (1922).mkv", 100.0, 1_700_000_000);
    for m in [&nueva, &vieja] {
        continuar::poner(&mut s, m.clone());
    }
    let uno = clave_de_visto("x", Path::new("Silo S01E01.mkv"));
    let dicho_que_no = Visto {
        visto: false,
        ..Visto::default()
    };
    crate::vistos::poner(&mut s, vec![(uno.clone(), Some(dicho_que_no.clone()))]);

    let tuyo = de_muestra(&s);
    assert_eq!(
        dichos(&tuyo.lotes[0]),
        ["3 que dejaste a medias, por donde ibas"]
    );
    assert_eq!((tuyo.lotes[0].ya, tuyo.lotes[1].ya), (1, 1));
    let (recibo, dicho, libros) = poner(&mut s, &tuyo);
    assert_eq!((dicho.len(), libros.len()), (3, 2));
    assert_eq!(s.continuar.miradas()[&nueva.obra], nueva);
    assert_eq!(s.continuar.miradas()[&vieja.obra].segundo, 800.0);
    assert_eq!(s.vistos.dicho(&uno), Some(&dicho_que_no));
    let dos = clave_de_visto("x", Path::new("Silo S01E02.mkv"));
    assert!(s.vistos.dicho(&dos).is_some_and(|v| v.visto));

    // Entre tanto se ha seguido viendo una: esa ya es de aquí. Y el recibo pasa por el disco.
    let general = mirada("/v/The General (1926).mkv", 2_000.0, 1_766_950_000);
    continuar::poner(&mut s, general.clone());
    let escrito = serde_json::to_vec(&recibo).expect("json");
    let recibo: Recibo = serde_json::from_slice(&escrito).expect("json");
    devolver(&mut s, Some(recibo));
    assert_eq!(s.continuar.miradas()[&vieja.obra], vieja);
    assert_eq!(s.continuar.miradas()[&general.obra], general);
    assert_eq!(
        s.continuar.miradas().len(),
        3,
        "la serie que no estaba se va"
    );
    assert!(s.vistos.dicho(&dos).is_none());
    assert_eq!(s.vistos.dicho(&uno), Some(&dicho_que_no));
}

#[test]
fn traer_dos_veces_guarda_lo_que_habia_antes_de_la_primera() {
    let de = |segundo, cuando| mirada("/v/Metropolis (1927).mkv", segundo, cuando);
    let recibo = |puesta: Mirada, habia| Recibo {
        apps: vec!["IINA".to_owned()],
        miradas: vec![(puesta, habia)],
        ..Recibo::default()
    };
    let junto = recibo(de(20.0, 2), Some(de(10.0, 1))).y(recibo(de(30.0, 3), Some(de(20.0, 2))));
    assert_eq!(junto.miradas, [(de(30.0, 3), Some(de(10.0, 1)))]);
    assert_eq!(junto.apps, ["IINA"]);
    // Si en medio se vio aquí, lo de antes es eso.
    let junto = recibo(de(20.0, 2), Some(de(10.0, 1))).y(recibo(de(40.0, 4), Some(de(25.0, 3))));
    assert_eq!(junto.miradas, [(de(40.0, 4), Some(de(25.0, 3)))]);
}

#[test]
fn se_ofrece_una_vez_y_donde_se_ven_las_cosas() {
    let mut s = State::default();
    assert_eq!(se_ofrece(&s), None, "sin esas apps no se dice nada");
    recibir(
        &mut s,
        Noticia::Hay(vec![App::Iina, App::Vlc, App::Calibre]),
    );
    assert_eq!(
        se_ofrece(&s).as_deref(),
        Some("Tráete lo tuyo de IINA, VLC y calibre")
    );
    s.biblioteca.sitio = Sitio::Papelera;
    assert_eq!(se_ofrece(&s), None);
    s.biblioteca.sitio = Sitio::Todo;
    contestar(&mut s, false);
    assert!(s.dialogo.is_none());
    recibir(&mut s, Noticia::Hay(vec![App::Iina]));
    assert_eq!(se_ofrece(&s), None, "ya ha contestado");
}

#[test]
fn lo_leido_de_un_archivo_que_ya_no_esta_vale_si_su_nombre_dice_que_es() {
    let lectura = Lectura {
        casa: None,
        conocidos: vec!["/v/rodaje.mkv".into()],
        almacen: Store::en_memoria().expect("base"),
        recibo: None,
    };
    let punto = |ruta: &str| Punto {
        ruta: ruta.into(),
        segundo: 600.0,
        duracion: None,
        cuando: 1,
    };
    let mut suyo = DeUna::nueva(App::Vlc);
    suyo.puntos = [
        "/v/rodaje.mkv",
        "/no/esta/clip.mkv",
        "/no/esta/Metropolis (1927).mkv",
    ]
    .map(punto)
    .to_vec();
    let suyo = lectura.con_sentido(suyo);
    let quedan: Vec<&Path> = suyo.puntos.iter().map(|p| p.ruta.as_path()).collect();
    assert_eq!(
        quedan,
        [
            Path::new("/v/rodaje.mkv"),
            Path::new("/no/esta/Metropolis (1927).mkv")
        ]
    );
    assert_eq!(suyo.sin_reconocer, 1);
}

#[test]
fn se_puede_dejar_fuera_una_app_o_un_programa() {
    let mut s = State::default();
    let hay = EnOtros {
        tuyo: de_muestra(&s),
        ..EnOtros::default()
    };
    s.dialogo = Some(Dialogo::Traer(Traida::Hallado(hay)));
    for i in 0..3 {
        alternar(&mut s, i);
    }
    let elegido = |s: &mut State| hallado(s).is_some_and(|h| hay_que_traer(&h.tuyo));
    assert!(!elegido(&mut s));
    alternar(&mut s, 1);
    assert!(elegido(&mut s));
    alternar_programa(&mut s, "Transmission");
    assert!(hallado(&mut s).is_some_and(|h| h.fuera.contains("Transmission")));
    alternar_programa(&mut s, "Transmission");
    assert!(hallado(&mut s).is_some_and(|h| h.fuera.is_empty()));
}

/// Lo que se trae de una app, puesto ya.
fn traida(s: &mut State, suyo: DeUna) -> Recibo {
    let mut tuyo = Tuyo {
        leidas: vec![(suyo.app, Ok(suyo))],
        ..Tuyo::default()
    };
    preparar(s, &mut tuyo);
    poner(s, &tuyo).0
}

fn a_medias(app: App, ruta: &str, segundo: f64, cuando: i64) -> DeUna {
    DeUna {
        puntos: vec![Punto {
            ruta: ruta.into(),
            segundo,
            duracion: Some(5_000.0),
            cuando,
        }],
        ..DeUna::nueva(app)
    }
}

/// Por dónde va una obra: el archivo y el segundo.
fn va(s: &State, ruta: &str) -> (String, f64) {
    let m = &s.continuar.miradas()[&identificar(Path::new(ruta)).obra("x")];
    (m.ruta.clone(), m.segundo)
}

#[test]
fn traer_otra_vez_por_donde_se_iba_nunca_hace_volver_atras() {
    let mut s = State::default();
    let (tres, cinco) = ("/v/Silo S01E03.mkv", "/v/Silo S01E05.mkv");
    let primera = traida(&mut s, a_medias(App::Iina, cinco, 900.0, 100));
    // Lo mismo otra vez, algo de antes en otra app, un episodio anterior y el mismo más atrás: nada cambia.
    for suyo in [
        a_medias(App::Iina, cinco, 900.0, 100),
        a_medias(App::Vlc, cinco, 1_200.0, 50),
        a_medias(App::Vlc, tres, 2_000.0, 200),
        a_medias(App::Kodi, cinco, 300.0, 300),
    ] {
        let app = suyo.app;
        assert!(traida(&mut s, suyo).miradas.is_empty(), "{app:?}");
        assert_eq!(va(&s, cinco), (cinco.to_owned(), 900.0), "{app:?}");
    }
    // Más adelante y más nuevo, sí; y al quitarlo todo no queda lo de la primera app.
    let segunda = traida(&mut s, a_medias(App::Kodi, cinco, 2_400.0, 400));
    assert_eq!(va(&s, cinco).1, 2_400.0);
    devolver(&mut s, Some(primera.y(segunda)));
    assert!(s.continuar.miradas().is_empty());
}

#[test]
fn lo_mismo_de_dos_apps_a_la_vez_se_quita_entero() {
    let mut s = State::default();
    let ruta = "/v/Metropolis (1927).mkv";
    let mut tuyo = Tuyo {
        leidas: [
            a_medias(App::Iina, ruta, 900.0, 100),
            a_medias(App::Vlc, ruta, 1_500.0, 200),
        ]
        .map(|d| (d.app, Ok(d)))
        .to_vec(),
        ..Tuyo::default()
    };
    preparar(&s, &mut tuyo);
    let (recibo, ..) = poner(&mut s, &tuyo);
    assert_eq!(va(&s, ruta).1, 1_500.0);
    devolver(&mut s, Some(recibo));
    assert!(s.continuar.miradas().is_empty());
}

#[test]
fn lo_que_aqui_consta_visto_no_vuelve_a_estar_a_medias() {
    let mut s = State::default();
    let ruta = "/v/Metropolis (1927).mkv";
    let clave = clave_de_visto("x", Path::new(ruta));
    let visto = Visto {
        visto: true,
        cuando: 100,
        ..Visto::default()
    };
    crate::vistos::poner(&mut s, vec![(clave.clone(), Some(visto.clone()))]);
    let recibo = traida(&mut s, a_medias(App::Iina, ruta, 900.0, 500));
    assert!(recibo.miradas.is_empty() && s.continuar.miradas().is_empty());
    assert_eq!(s.vistos.dicho(&clave), Some(&visto));
}

#[test]
fn traer_otra_vez_lo_visto_deja_lo_de_antes_como_estaba() {
    let mut s = State::default();
    let pelicula = |titulo: &str, cuando| motor::Visto {
        que: Que::Pelicula {
            titulo: titulo.to_owned(),
            año: Some(1927),
            imdb: None,
        },
        cuando,
    };
    let de = |app, vistos| DeUna {
        vistos,
        ..DeUna::nueva(app)
    };
    let una = traida(&mut s, de(App::Trakt, vec![pelicula("Metropolis", 100)]));
    let antes: Vec<Visto> = s.vistos.todos().map(|(_, v)| v.clone()).collect();
    let otra = traida(
        &mut s,
        de(
            App::Letterboxd,
            vec![pelicula("Metropolis", 900), pelicula("Amanecer", 900)],
        ),
    );
    assert_eq!((una.vistos.len(), otra.vistos.len()), (1, 1));
    assert_eq!(s.vistos.todos().count(), 2);
    assert!(
        s.vistos.todos().any(|(_, v)| *v == antes[0]),
        "con su fecha"
    );
    devolver(&mut s, Some(una.y(otra)));
    assert_eq!(s.vistos.todos().count(), 0);
}

#[test]
fn traer_otra_vez_los_podcast_suma_y_al_quitarlos_se_quedan_los_de_aqui() {
    let mut s = State::default();
    let suyo = Seguido {
        url: "https://a.org/propio".to_owned(),
        titulo: "El de siempre".to_owned(),
        ..Seguido::default()
    };
    s.musica.podcast.seguidos = vec![suyo.clone()];
    let de = |app, canales: &[&str]| DeUna {
        programas: canales
            .iter()
            .map(|c| motor::Programa {
                titulo: "Otro nombre".to_owned(),
                canal: (*c).to_owned(),
                ..motor::Programa::default()
            })
            .collect(),
        ..DeUna::nueva(app)
    };
    let (propio, uno, dos) = (suyo.url.as_str(), "https://b.org/1", "https://b.org/2");
    let una = traida(&mut s, de(App::Podcasts, &[propio, uno]));
    let otra = traida(&mut s, de(App::Opml, &[uno, dos]));
    let quedan = |s: &State| -> Vec<String> {
        let suyos = s.musica.podcast.seguidos.iter();
        suyos.map(|x| x.url.clone()).collect()
    };
    assert_eq!(quedan(&s), [propio, uno, dos]);
    assert_eq!(s.musica.podcast.seguidos[0], suyo, "el de aquí no se toca");
    devolver(&mut s, Some(una.y(otra)));
    assert_eq!(s.musica.podcast.seguidos, [suyo]);
}

fn un_libro() -> DeUna {
    DeUna {
        libros: vec![Libro {
            titulo: "El faro".to_owned(),
            subrayados: vec![motor::Subrayado {
                dice: "la ven los que se han perdido".to_owned(),
                ..motor::Subrayado::default()
            }],
            ..Libro::default()
        }],
        ..a_medias(App::KoReader, "/v/Metropolis (1927).mkv", 900.0, 100)
    }
}

/// Con el disco lleno no se puede escribir el recibo: no se da por traído nada, y no queda nada a medias.
#[test]
fn sin_poder_guardarlo_se_deja_todo_como_estaba() {
    use std::os::unix::fs::PermissionsExt as _;
    let mut s = State::default();
    let mut tuyo = Tuyo {
        leidas: vec![(App::KoReader, Ok(un_libro()))],
        ..Tuyo::default()
    };
    preparar(&s, &mut tuyo);
    let (recibo, _, libros) = poner(&mut s, &tuyo);
    s.entorno.fin_de_la_fila().recv().expect("escrito");
    let almacen = s.entorno.motores().store().clone();
    let carpeta =
        std::env::temp_dir().join(format!("undaload-de-otras-lleno-{}", std::process::id()));
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    let ruta = carpeta.join(RECIBO);
    let permiso = |modo| {
        let modo = std::fs::Permissions::from_mode(modo);
        std::fs::set_permissions(&carpeta, modo).expect("permisos");
    };
    permiso(0o500);
    let fin = guardar(&almacen, Some(&ruta), &libros, &recibo);
    permiso(0o700);
    assert!(fin.is_err());
    assert_eq!(almacen.apuntes(&libros[0].clave).expect("base"), None);
    recibir(&mut s, Noticia::SinGuardar(Box::new(recibo.clone())));
    assert!(s.continuar.miradas().is_empty() && s.biblioteca.vueltas.is_empty());

    // Con sitio, sí: y entonces ya se puede deshacer.
    let (recibo, _, libros) = poner(&mut s, &tuyo);
    s.entorno.fin_de_la_fila().recv().expect("escrito");
    guardar(&almacen, Some(&ruta), &libros, &recibo).expect("guardado");
    assert!(almacen.apuntes(&libros[0].clave).expect("base").is_some());
    assert_eq!(
        leer_recibo(&ruta).map(|r| r.apps),
        Some(vec!["KOReader".to_owned()])
    );
    recibir(&mut s, Noticia::Guardado);
    assert!(matches!(s.biblioteca.vueltas[..], [Vuelta::DeOtras]));
    let _ = std::fs::remove_dir_all(&carpeta);
}

/// Si la base no ha aceptado por dónde se iba, tampoco vale, aunque el recibo sí se pudiera escribir.
#[test]
fn lo_que_no_ha_llegado_a_la_base_no_se_da_por_traido() {
    let otra = Store::en_memoria().expect("base");
    let mut s = State::default();
    let mut tuyo = Tuyo {
        leidas: vec![(App::KoReader, Ok(un_libro()))],
        ..Tuyo::default()
    };
    preparar(&s, &mut tuyo);
    let (recibo, _, libros) = poner(&mut s, &tuyo);
    assert!(guardar(&otra, None, &libros, &recibo).is_err());
    assert_eq!(otra.apuntes(&libros[0].clave).expect("base"), None);
}

/// Una canción en la Biblioteca y en la música, con su título y su artista.
fn con_canciones(s: &mut State, cuales: &[(&str, &str, u32)]) {
    use undaload_engines::musica::{Cancion, Etiquetas, Oida, Pieza};
    use undaload_engines::store::Elemento;
    let fichas: Vec<Ficha> = cuales
        .iter()
        .zip(1..)
        .map(|((ruta, ..), id)| {
            let e = Elemento {
                id,
                ruta: (*ruta).into(),
                tamano: 4_000_000,
                ..Elemento::default()
            };
            let l = crate::biblioteca::Lectura::de(&e.ruta, false, &[]);
            Ficha::nueva(e, l)
        })
        .collect();
    s.biblioteca.poner_fichas(std::sync::Arc::new(fichas));
    let canciones: Vec<std::sync::Arc<Cancion>> = cuales
        .iter()
        .zip(1..)
        .map(|((ruta, titulo, veces), id)| {
            std::sync::Arc::new(Cancion {
                pieza: Pieza {
                    id,
                    ruta: (*ruta).into(),
                    tamano: 4_000_000,
                    ..Pieza::default()
                },
                e: Some(Etiquetas {
                    titulo: Some((*titulo).to_owned()),
                    artista: Some("Orquesta de la Bahía".to_owned()),
                    duracion: 185.2,
                    ..Etiquetas::default()
                }),
                oida: Oida {
                    veces: *veces,
                    ..Oida::default()
                },
                ..Cancion::default()
            })
        })
        .collect();
    let motores = s.entorno.motores();
    for c in canciones.iter().filter(|c| c.oida.veces > 0) {
        let guardada = motores.store().guardar_oida(&c.pieza.ruta, &c.oida);
        guardada.expect("lo que se ve es lo que hay en la base");
    }
    s.musica.indice = std::rc::Rc::new(crate::musica::Indice::nuevo(&canciones));
    s.musica.fichas = canciones;
}

#[test]
fn de_apple_music_se_dice_que_trae_y_que_se_queda_alli() {
    let tuyo = de_muestra_de_musica(&State::default());
    let [lote] = &tuyo.lotes[..] else {
        panic!("una app")
    };
    assert_eq!(
        dichos(lote),
        [
            "3 canciones, con las veces que las has oído",
            "2 canciones favoritas",
            "2 canciones con tus estrellas",
            "2 listas de canciones",
            "Su música se verá en tu Biblioteca, sin moverla de su sitio",
        ]
    );
    let renglones = lote.renglones();
    assert_eq!(renglones[0].cuales, "Pleamar, Bajamar, Resaca");
    assert_eq!(
        renglones[4].cuales,
        "/Users/ana/Music/Music/Media.localized/Music"
    );
    assert_eq!(
        lote.se_queda().as_deref(),
        Some("Hay una canción que no está en este Mac o que solo suena en Apple Music.")
    );
}

#[test]
fn de_apple_music_lo_de_aqui_no_se_pisa_y_al_quitarlo_vuelve() {
    let mut s = State::default();
    // La que Apple solo tiene en internet está aquí en otro sitio, y se ha oído más.
    let mareas = "/Users/ana/Music/Music/Media.localized/Music/Orquesta de la Bahía/Mareas";
    let (pleamar, resaca) = (
        format!("{mareas}/01 Pleamar.m4a"),
        format!("{mareas}/03 Resaca.m4a"),
    );
    con_canciones(
        &mut s,
        &[
            (pleamar.as_str(), "Pleamar", 2),
            ("/yo/Solo.flac", "Solo en la suya", 40),
        ],
    );
    let tuyo = de_muestra_de_musica(&s);
    let lote = &tuyo.lotes[0];
    assert_eq!(lote.se_queda().as_deref(), None, "ahora están todas");
    let coche = &lote.musica.listas[0];
    assert_eq!(coche.0, "Para el coche");
    assert_eq!(coche.1[2], PathBuf::from("/yo/Solo.flac"));

    let mut lote = lote.clone();
    lote.musica.carpetas.clear();
    let tuyo = Tuyo {
        lotes: vec![lote],
        ..Tuyo::default()
    };
    let (recibo, dicho, _) = poner(&mut s, &tuyo);
    assert_eq!(dicho.len(), 1);
    let veces = |s: &State, ruta: &str| s.musica.ficha(Path::new(ruta)).map(|c| c.oida.veces);
    assert_eq!(veces(&s, &pleamar), Some(48));
    assert_eq!(veces(&s, "/yo/Solo.flac"), Some(40), "aquí se ha oído más");
    let favorita = |s: &State| s.biblioteca.ficha(1).is_some_and(|f| f.e.favorito);
    assert!(favorita(&s));
    let bajamar = format!("{mareas}/02 Bajamar.m4a");
    assert!(s.musica.se_espera(Path::new(&bajamar)), "en cuanto llegue");
    let ficha = s.biblioteca.ficha_compartida(1).expect("está");
    assert_eq!(corregir::estrellas_de(&s, &ficha), Some(5));
    s.entorno.fin_de_la_fila().recv().expect("escrito");
    let almacen = s.entorno.motores().store().clone();
    guardar(&almacen, None, &[], &recibo).expect("está todo en la base");
    assert_eq!(almacen.listas().expect("listas").len(), 2);
    let oidas = almacen.oidas().expect("oídas");
    assert_eq!(oidas[Path::new(&resaca)].0, 7);

    // El recibo pasa por el disco, y una lista ya es de aquí: se ha cambiado.
    let mut mia = almacen.listas().expect("listas").remove(0);
    mia.nombre = "Mi domingo".to_owned();
    almacen.guardar_lista(&mia).expect("guardada");
    let escrito = serde_json::to_vec(&recibo).expect("json");
    devolver(&mut s, serde_json::from_slice(&escrito).expect("json"));
    s.entorno.fin_de_la_fila().recv().expect("escrito");
    assert_eq!(veces(&s, &pleamar), Some(2));
    assert!(!favorita(&s) && !s.musica.se_espera(Path::new(&bajamar)));
    assert_eq!(corregir::estrellas_de(&s, &ficha), None);
    let quedan = almacen.listas().expect("listas");
    let quedan: Vec<_> = quedan.iter().map(|l| l.nombre.as_str()).collect();
    assert_eq!(quedan, ["Mi domingo"]);
}

/// Suena una mientras se mira qué traer: la suya se queda como está, y lo demás llega.
#[test]
fn lo_que_suena_entretanto_no_impide_traer_lo_de_apple_music() {
    let mut s = State::default();
    let ruta =
        "/Users/ana/Music/Music/Media.localized/Music/Orquesta de la Bahía/Mareas/01 Pleamar.m4a";
    con_canciones(&mut s, &[(ruta, "Pleamar", 2)]);
    let mut lote = de_muestra_de_musica(&s).lotes[0].clone();
    lote.musica.carpetas.clear();
    con_canciones(&mut s, &[(ruta, "Pleamar", 3)]);
    let tuyo = Tuyo {
        lotes: vec![lote],
        ..Tuyo::default()
    };
    let (recibo, ..) = poner(&mut s, &tuyo);
    s.entorno.fin_de_la_fila().recv().expect("escrito");
    let almacen = s.entorno.motores().store().clone();
    guardar(&almacen, None, &[], &recibo).expect("está todo en la base");
    assert_eq!(almacen.oidas().expect("oídas")[Path::new(ruta)].0, 3);
    assert_eq!(almacen.listas().expect("listas").len(), 2);
}

#[test]
fn traer_otra_vez_la_de_apple_music_no_suma_ni_repite() {
    let mut s = State::default();
    let ruta =
        "/Users/ana/Music/Music/Media.localized/Music/Orquesta de la Bahía/Mareas/01 Pleamar.m4a";
    con_canciones(&mut s, &[(ruta, "Pleamar", 0)]);
    let primera = de_muestra_de_musica(&s);
    let mut lote = primera.lotes[0].clone();
    lote.musica.carpetas.clear();
    let tuyo = Tuyo {
        lotes: vec![lote],
        ..Tuyo::default()
    };
    poner(&mut s, &tuyo);
    s.entorno.fin_de_la_fila().recv().expect("escrito");
    let almacen = s.entorno.motores().store().clone();
    s.musica.listas = almacen.listas().expect("listas");
    let segunda = de_muestra_de_musica(&s);
    let m = &segunda.lotes[0].musica;
    assert!(m.listas.is_empty() && m.estrellas.is_empty() && m.favoritas.is_empty());
    assert!(!m.oidas.iter().any(|(r, ..)| r == Path::new(ruta)));
}

#[test]
fn nunca_se_anade_un_disco_entero_ni_la_carpeta_personal() {
    let de = |rutas: &[&str], suya: Option<&str>| {
        carpetas_de(rutas.iter().map(Path::new), suya.map(Path::new))
    };
    let suya = Some("/Users/ana/Music/Media");
    assert_eq!(
        de(
            &[
                "/Users/ana/Music/Media/Music/A/1.mp3",
                "/Users/ana/Music/Media/Music/B/2.mp3",
                "/Volumes/Disco/Cosas/3.mp3",
                "/Volumes/Disco/Cosas/Más/4.mp3",
            ],
            suya
        ),
        [
            Path::new("/Users/ana/Music/Media/Music"),
            Path::new("/Volumes/Disco/Cosas")
        ]
    );
    // Un archivo que dice que su música cuelga del disco entero, y canciones sueltas arriba del todo.
    assert_eq!(
        de(&["/Users/ana/Cosas/X/1.mp3"], Some("/")),
        [Path::new("/Users/ana/Cosas/X")]
    );
    assert!(de(&["/Users/ana/1.mp3", "/Volumes/Disco/2.mp3"], None).is_empty());
}
