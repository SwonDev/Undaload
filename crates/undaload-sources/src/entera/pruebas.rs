//! Obras enteras montadas con títulos como los que dan las fuentes.

use super::*;
use crate::fichas::{Obra, Serie, TemporadaPublica};
use crate::publicacion::nombre_llano;

/// Una copia de prueba: título, categoría, gigas y cuántos la comparten.
struct Hoja(&'static str, Category, f64, u64);

fn montar(
    hojas: &[Hoja],
    ficha: Option<&Ficha>,
    consulta: &str,
    categoria: Option<Category>,
) -> Entera {
    let lecturas: Vec<Lectura> = hojas
        .iter()
        .map(|h| leer(h.0, h.1, Idioma::NoDice))
        .collect();
    let visibles: Vec<String> = hojas
        .iter()
        .map(|h| {
            let f = crate::obra::leer(h.0, h.1);
            if f.titulo.is_empty() {
                h.0.to_owned()
            } else {
                f.titulo
            }
        })
        .collect();
    let programas: Vec<_> = hojas
        .iter()
        .map(|h| crate::programa::leer(h.0, h.1))
        .collect();
    let copias: Vec<Copia<'_>> = hojas
        .iter()
        .zip(&lecturas)
        .zip(&visibles)
        .zip(&programas)
        .enumerate()
        .map(|(i, (((h, lectura), visible), programa))| Copia {
            titulo: h.0,
            visible,
            lectura,
            categoria: h.1,
            bytes: Some((h.2 * 1e9) as u64),
            quienes: Some(h.3),
            publicada: None,
            programa: Some(programa),
            se_puede: true,
            autor: None,
            plataforma: h.3 == 0,
            oficial: false,
            aqui: None,
            nota: 1_000 - i as u32,
        })
        .collect();
    ordenar(
        &copias,
        &Pedido {
            consulta,
            año: None,
            nombres: &[],
            ficha,
            categoria,
            hoy: "2026-12-23",
            acabada: true,
        },
    )
}

fn publica(nombre: &str, cuantos: &[(u32, u32, &str)]) -> Ficha {
    Ficha {
        nombre: nombre.to_owned(),
        serie: Some(Serie {
            nombre: nombre.to_owned(),
            url: "https://www.tvmaze.com/shows/1".to_owned(),
            estreno: Some(2015),
            sigue: true,
            corrida: false,
            cuenta: String::new(),
            generos: vec!["Drama".to_owned()],
            nota: None,
            minutos: None,
            clase: "Serie de animación".to_owned(),
            temporadas: cuantos
                .iter()
                .map(|(t, n, año)| TemporadaPublica {
                    numero: *t,
                    episodios: (1..=*n)
                        .map(|e| Episodio {
                            numero: e,
                            fecha: format!("{año}-10-{e:02}"),
                            titulo: String::new(),
                        })
                        .collect(),
                })
                .collect(),
        }),
        ..Ficha::default()
    }
}

fn claves(e: &Entera) -> Vec<String> {
    e.bloques.iter().map(Bloque::clave).collect()
}

fn temporada(e: &Entera, n: u32) -> &Temporada {
    e.bloques
        .iter()
        .find_map(|b| match &b.cuerpo {
            Cuerpo::Temporada(t) if t.numero == n => Some(t),
            _ => None,
        })
        .expect("está la temporada")
}

fn nombres_de(e: &Entera, clase: Clase) -> Vec<String> {
    e.bloques
        .iter()
        .filter(|b| b.clase == clase)
        .filter_map(|b| match &b.cuerpo {
            Cuerpo::Filas(f) => Some(f.iter().map(|f| f.nombre.clone())),
            Cuerpo::Temporada(_) => None,
        })
        .flatten()
        .collect()
}

fn lectura(id: &str, tipo: Tipo, nombre: &str, dato: &str) -> crate::fichas::Lectura {
    crate::fichas::Lectura {
        id: id.to_owned(),
        tipo,
        nombre: nombre.to_owned(),
        dato: dato.to_owned(),
        tambien: None,
    }
}

/// Se pidió el libro y solo salió la ficha de la película: la tarjeta decía «Veinte mil leguas bajo el mar (película de 1907)».
#[test]
fn un_libro_no_toma_el_nombre_de_la_pelicula() {
    let pelicula = "Veinte mil leguas bajo el mar (película de 1907)";
    let mut ficha = Ficha {
        nombre: pelicula.to_owned(),
        nombres: vec!["Vingt mille lieues sous les mers".to_owned()],
        lecturas: vec![lectura(
            "Q1",
            Tipo::Pelicula,
            pelicula,
            "película de 1907 dirigida por Georges Méliès",
        )],
        ..Ficha::default()
    };
    let hojas = [Hoja(
        "Vingt mille lieues sous les mers — Jules Verne",
        Category::Libros,
        0.1,
        5,
    )];
    let consulta = "Veinte mil leguas bajo el mar";
    for categoria in [Some(Category::Libros), None] {
        let e = montar(&hojas, Some(&ficha), consulta, categoria);
        assert_eq!(e.titulo, consulta, "{categoria:?}");
        let filas = nombres_de(&e, Clase::Libros);
        assert!(!filas.is_empty(), "{categoria:?}");
        let dicho = format!("{} {}", e.que_es, filas.join(" "));
        assert!(
            !dicho.contains("elícula") && !dicho.contains("1907"),
            "{dicho}"
        );
    }
    // Con la de la novela, su nombre; y la película, el suyo, sin lo que la distingue.
    let novela = "Veinte mil leguas de viaje submarino";
    ficha.nombres.push(novela.to_owned());
    ficha
        .lecturas
        .push(lectura("Q2", Tipo::Libro, novela, "novela de Jules Verne"));
    assert_eq!(ficha.nombre_para(Familia::Libro), Some(novela));
    assert_eq!(ficha.nombre_para(Familia::Cine), Some(consulta));
}

/// Lo que ya se llamaba bien sigue igual.
#[test]
fn el_nombre_de_una_ficha_solo_cambia_si_no_es_el_suyo() {
    let de = |nombre: &str, tipo: Tipo, familia: Familia| {
        let ficha = Ficha {
            nombre: nombre.to_owned(),
            lecturas: vec![lectura("Q1", tipo, nombre, "")],
            ..Ficha::default()
        };
        ficha.nombre_para(familia).map(str::to_owned)
    };
    assert_eq!(
        de("Dune", Tipo::Libro, Familia::Libro).as_deref(),
        Some("Dune")
    );
    assert_eq!(
        de("Dune", Tipo::Libro, Familia::Cine).as_deref(),
        Some("Dune")
    );
    assert_eq!(de("Blade Runner", Tipo::Pelicula, Familia::Libro), None);
    assert_eq!(
        de("Blade Runner", Tipo::Pelicula, Familia::Cine).as_deref(),
        Some("Blade Runner")
    );
    // El paréntesis es suyo si no dice qué es.
    for suyo in [
        "Birds of Prey (y la fantabulosa emancipación)",
        "The Beatles (The White Album)",
    ] {
        assert_eq!(
            de(suyo, Tipo::Pelicula, Familia::Cine).as_deref(),
            Some(suyo)
        );
    }
    assert_eq!(
        de("Nosferatu (1922 film)", Tipo::Pelicula, Familia::Cine).as_deref(),
        Some("Nosferatu")
    );
    // Un manga se conoce por su serie.
    let serie = publica("Fundación", &[(1, 2, "2021")]);
    assert_eq!(serie.nombre_para(Familia::Libro), Some("Fundación"));
    assert_eq!(serie.nombre_para(Familia::Serie), Some("Fundación"));
}

/// De «Firefly» quedaron tres sin emitir, y sin fecha: se bajan como los demás. De una que sigue, sin fecha es que falta.
#[test]
fn de_una_serie_acabada_tambien_cuenta_el_que_no_dice_su_fecha() {
    let mut ficha = publica("Firefly", &[(1, 14, "2002")]);
    let hojas = [Hoja("Firefly S01 1080p BluRay", Category::Tv, 20.0, 90)];
    let mut emitidos = |sigue: bool| {
        let serie = ficha.serie.as_mut().expect("es una serie");
        serie.sigue = sigue;
        for e in &mut serie.temporadas[0].episodios[11..] {
            e.fecha.clear();
            e.titulo = format!("El {}", e.numero);
        }
        let entera = montar(&hojas, Some(&ficha), "firefly", None);
        let t = temporada(&entera, 1);
        let falta = t.por_salir.as_ref().map(|e| e.numero);
        (t.emitidos.as_ref().map(Vec::len), t.titulos.len(), falta)
    };
    assert_eq!(emitidos(true), (Some(11), 0, Some(12)));
    assert_eq!(emitidos(false), (Some(14), 3, None));
}

const ANIME: Category = Category::Anime;

#[test]
fn sin_datos_publicos_se_dice_lo_encontrado_y_nada_mas() {
    let hojas = [
        Hoja("One Punch Man S01 1080p", ANIME, 9.0, 9),
        Hoja("One Punch Man S02 1080p", ANIME, 9.0, 9),
        Hoja("One Punch Man S02E03 1080p", ANIME, 1.0, 9),
    ];
    let e = montar(&hojas, None, "one punch", None);
    assert_eq!(e.titulo, "One Punch Man", "sale de lo que más se repite");
    assert_eq!(claves(&e), ["Temporada(1)", "Temporada(2)"]);
    assert_eq!(temporada(&e, 1).hay(Lengua::NoDice), Some(Hay::Paquete));
    assert_eq!(temporada(&e, 1).emitidos, None);
}

#[test]
fn la_numeracion_corrida_se_reparte_entre_las_temporadas() {
    let ficha = publica(
        "Naruto",
        &[(1, 10, "2002"), (2, 10, "2003"), (3, 5, "2004")],
    );
    let hojas = [
        Hoja("[Grupo] Naruto - 12 [720p]", ANIME, 0.3, 9),
        Hoja("[Grupo] Naruto (001-025) [Batch]", ANIME, 9.0, 9),
        Hoja("Naruto S01E15 720p", ANIME, 0.3, 9),
        Hoja("[Grupo] Naruto Shippuden - 05 [720p]", ANIME, 0.3, 9),
    ];
    let e = montar(&hojas, Some(&ficha), "naruto", Some(ANIME));
    let segunda: Vec<_> = temporada(&e, 2)
        .piezas
        .iter()
        .map(|p| (p.copia, p.alcance, p.temporadas))
        .collect();
    assert_eq!(
        segunda,
        [
            (0, Alcance::Tramo(2, 2), 1),
            (1, Alcance::Entera, 3),
            (2, Alcance::Tramo(5, 5), 1)
        ]
    );
    // Shippuden es otra serie: no rellena la primera temporada de esta.
    assert!(temporada(&e, 1).piezas.iter().all(|p| p.copia != 3));
}

#[test]
fn las_peliculas_de_una_saga_van_por_año_y_las_copias_de_una_juntas() {
    let c = Category::Movies;
    let hojas = [
        Hoja("Dune Part Two (2024) [1080p] [BluRay]", c, 9.0, 90),
        Hoja("Dune (1984) 1080p BrRip x264", c, 2.0, 30),
        Hoja("Dune Part One (2021) 2160p WEBRip", c, 19.0, 60),
        Hoja("Dune (2021) (1080p HMAX WEB-DL)", c, 9.0, 80),
        Hoja("Dune Castellano 2021 1080p", c, 9.0, 5),
    ];
    let e = montar(&hojas, None, "dune", None);
    let Cuerpo::Filas(filas) = &e.bloques[0].cuerpo else {
        panic!("son filas");
    };
    let años: Vec<_> = filas.iter().map(|f| (f.año, f.copias.len())).collect();
    assert_eq!(años, [(Some(1984), 1), (Some(2021), 3), (Some(2024), 1)]);
    assert_eq!(
        filas[1].lenguas.iter().map(|(l, _)| *l).collect::<Vec<_>>(),
        [Lengua::Castellano, Lengua::NoDice]
    );
    assert_eq!(e.familia, Familia::Cine);
}

#[test]
fn de_un_grupo_los_discos_por_año_y_aparte_los_directos_y_los_recopilatorios() {
    let c = Category::Music;
    let hojas = [
        Hoja("Pink Floyd - The Wall (1979) [FLAC]", c, 0.5, 90),
        Hoja(
            "Pink Floyd - The Dark Side of the Moon (1973) [FLAC]",
            c,
            0.4,
            90,
        ),
        Hoja(
            "Pink Floyd - The Dark Side Of The Moon [MP3 320]",
            c,
            0.1,
            50,
        ),
        Hoja("Pink Floyd - Live at Pompeii (2025) [FLAC]", c, 0.9, 20),
        Hoja("Pink Floyd Discography [mp3@320kbps]", c, 6.0, 70),
        Hoja("Pink Floyd - Animals (2018 Remix) [FLAC]", c, 0.9, 20),
    ];
    let e = montar(&hojas, None, "pink floyd", Some(c));
    assert_eq!(claves(&e), ["Discos", "Directos", "Recopilatorios"]);
    assert_eq!(
        nombres_de(&e, Clase::Discos),
        ["The Dark Side of the Moon", "The Wall", "Animals"]
    );
}

#[test]
fn de_una_autora_los_libros_por_serie_y_orden_y_los_audiolibros_aparte() {
    let c = Category::Libros;
    let hojas = [
        Hoja(
            "Brandon Sanderson - The Well of Ascension (Mistborn #2) epub",
            c,
            0.01,
            9,
        ),
        Hoja(
            "Brandon Sanderson - The Final Empire (Mistborn #1) epub",
            c,
            0.01,
            9,
        ),
        Hoja("Elantris by Brandon Sanderson EPUB", c, 0.01, 9),
        Hoja("Brandon Sanderson - Warbreaker [Audiobook]", c, 0.9, 9),
    ];
    let ficha = Ficha {
        nombre: "Brandon Sanderson".to_owned(),
        quien: Some(crate::fichas::Quien {
            tipo: Tipo::Autoria,
            nombre: "Brandon Sanderson".to_owned(),
            url: "https://openlibrary.org/authors/OL1394865A".to_owned(),
        }),
        ..Ficha::default()
    };
    let e = montar(&hojas, Some(&ficha), "brandon sanderson", Some(c));
    let titulos: Vec<String> = e.bloques.iter().map(Bloque::titulo).collect();
    assert_eq!(titulos, ["Mistborn", "Otros libros", "Audiolibros"]);
    assert_eq!(
        nombres_de(&e, Clase::Libros),
        ["The Final Empire", "The Well of Ascension", "Elantris"]
    );
}

#[test]
fn de_un_modelo_una_fila_por_tamaño_del_menor_al_mayor() {
    let c = Category::Modelos;
    let hojas = [
        Hoja("Qwen3-30B-A3B-Q4_K_M.gguf", c, 18.0, 9),
        Hoja("Qwen3-8B-Q4_K_M.gguf", c, 5.0, 9),
        Hoja("Qwen3-8B-Q8_0.gguf", c, 9.0, 9),
        Hoja("Qwen3-0.6B-Q8_0.gguf", c, 0.6, 9),
    ];
    let e = montar(&hojas, None, "qwen3", Some(c));
    assert_eq!(
        nombres_de(&e, Clase::Modelos),
        ["Qwen3 0.6B", "Qwen3 8B", "Qwen3 30B A3B"]
    );
}

#[test]
fn de_lo_que_no_existe_no_sale_nada() {
    let hojas = [Hoja(
        "Crónicas marcianas (1980) DVDRip",
        Category::Movies,
        1.0,
        9,
    )];
    let e = montar(&hojas, None, "las crónicas de zarbulón", None);
    assert!(e.bloques.is_empty() && e.menciones.is_empty());
}

#[test]
fn siempre_sale_en_el_mismo_orden() {
    let hojas = [
        Hoja("Fargo S01 1080p", Category::Tv, 9.0, 9),
        Hoja("Fargo (1996) 1080p", Category::Movies, 9.0, 9),
    ];
    let una = montar(&hojas, None, "fargo", None);
    for _ in 0..8 {
        assert_eq!(montar(&hojas, None, "fargo", None), una);
    }
}

#[test]
fn complete_sin_temporada_es_la_serie_entera_salvo_que_hable_del_disco() {
    let ficha = publica("Breaking Bad", &[(1, 7, "2008"), (2, 13, "2009")]);
    let c = Category::Tv;
    let hojas = [
        Hoja(
            "Breaking.Bad.Complete.1080p.BluRay.x265-HazMatt",
            c,
            60.0,
            90,
        ),
        Hoja("Breaking Bad COMPLETE BLURAY", c, 40.0, 9),
        Hoja("1884- Breaking Bad S01 1080p", c, 9.0, 9),
    ];
    let e = montar(&hojas, Some(&ficha), "breaking bad", None);
    assert_eq!(claves(&e), ["Temporada(1)", "Temporada(2)", "SinTemporada"]);
    assert_eq!(temporada(&e, 1).piezas.len(), 2);
    assert_eq!(temporada(&e, 2).piezas.len(), 1);
    assert!(e.menciones.is_empty());
}

#[test]
fn una_letra_doblada_no_hace_otra_serie() {
    let ficha = publica("Naruto", &[(1, 220, "2002")]);
    let c = Category::Anime;
    let hojas = [
        Hoja("[A] Naruto Shippuden - 080 [1080p]", c, 1.0, 9),
        Hoja("[B] Naruto Shippuuden - 081 [1080p]", c, 1.0, 9),
        Hoja("[B] Naruto Shippuuden - 082 [1080p]", c, 1.0, 9),
    ];
    let e = montar(&hojas, Some(&ficha), "naruto", None);
    assert_eq!(nombres_de(&e, Clase::Derivadas).len(), 1);
}

#[test]
fn lo_que_solo_dice_los_años_reune_varios_discos() {
    let c = Category::Music;
    let hojas = [
        Hoja("PINK FLOYD - 1973 to 1983 AC3 5.1 Surround", c, 5.0, 9),
        Hoja("PINK FLOYD 1967 - 1994 AC3 5.1 Surround", c, 5.0, 9),
        Hoja("Pink Floyd - 1967-1972 Cre-ation (2016)", c, 1.0, 9),
    ];
    let e = montar(&hojas, None, "pink floyd", Some(c));
    let mut juntos = nombres_de(&e, Clase::Recopilatorios);
    juntos.sort();
    assert_eq!(juntos, ["De 1967 a 1994", "De 1973 a 1983"]);
}

#[test]
fn quien_firma_con_otra_persona_no_hace_un_paquete() {
    let c = Category::Libros;
    let ficha = Ficha {
        nombre: "Brandon Sanderson".to_owned(),
        quien: Some(crate::fichas::Quien {
            tipo: Tipo::Autoria,
            nombre: "Brandon Sanderson".to_owned(),
            url: "https://openlibrary.org/authors/OL1394865A".to_owned(),
        }),
        ..Ficha::default()
    };
    let hojas = [
        Hoja(
            "Brandon Sanderson, Janci Patterson - ReDawn epub",
            c,
            0.01,
            9,
        ),
        Hoja("Brandon Sanderson, Robert Jordan (epub)", c, 0.1, 9),
    ];
    let e = montar(&hojas, Some(&ficha), "brandon sanderson", Some(c));
    let nombres = nombres_de(&e, Clase::Libros);
    assert!(nombres.iter().any(|n| n.contains("ReDawn")), "{nombres:?}");
    assert!(nombres.contains(&"Varios en un paquete".to_owned()));
}

#[test]
fn el_numero_de_un_libro_en_su_serie_no_es_un_episodio() {
    let c = Category::Libros;
    let ficha = Ficha {
        nombre: "Brandon Sanderson".to_owned(),
        quien: Some(crate::fichas::Quien {
            tipo: Tipo::Autoria,
            nombre: "Brandon Sanderson".to_owned(),
            url: "https://openlibrary.org/authors/OL1394865A".to_owned(),
        }),
        ..Ficha::default()
    };
    let hojas = [
        Hoja(
            "The Way of Kings by Brandon Sanderson (Stormlight Archive 01)",
            c,
            0.01,
            9,
        ),
        Hoja(
            "Starsight (Skyward, n. 2) by Brandon Sanderson EPUB",
            c,
            0.01,
            9,
        ),
        Hoja(
            "Brandon Sanderson - [Stormlight Archive 02] - Words of Radiance",
            c,
            0.01,
            9,
        ),
        Hoja(
            "Sanderson Brandon - Nacidos De La Bruma 03 - El Héroe De",
            c,
            0.01,
            9,
        ),
        // El mismo, sin decir la serie: no se pierde ninguna de las dos copias.
        Hoja("Starsight by Brandon Sanderson EPUB", c, 0.01, 9),
    ];
    let e = montar(&hojas, Some(&ficha), "brandon sanderson", Some(c));
    let dentro: usize = e.bloques.iter().map(Bloque::copias).sum();
    assert_eq!(dentro, hojas.len(), "{e:#?}");
}

fn filas_de(e: &Entera, clase: Clase) -> Vec<&Fila> {
    e.bloques
        .iter()
        .filter(|b| b.clase == clase)
        .filter_map(|b| match &b.cuerpo {
            Cuerpo::Filas(f) => Some(f.iter()),
            Cuerpo::Temporada(_) => None,
        })
        .flatten()
        .collect()
}

fn con_peliculas(nombre: &str, suyas: &[(&str, u16)]) -> Ficha {
    let cuerpo = |(i, (n, año)): (usize, &(&str, u16))| Obra {
        id: format!("wd:Q{i}"),
        nombre: (*n).to_owned(),
        llanos: vec![nombre_llano(n)],
        año: Some(*año),
        clase: Clase::Peliculas,
        fuera: None,
    };
    Ficha {
        nombre: nombre.to_owned(),
        obras: suyas.iter().enumerate().map(cuerpo).collect(),
        ..Ficha::default()
    }
}

const CINE: Category = Category::Movies;

/// Lo que pasó con un corto: una fila por cada forma de escribir la copia.
#[test]
fn una_pelicula_es_una_fila_la_escriban_como_la_escriban() {
    let hojas = [
        Hoja("El Faro (2010) 1080p BluRay", CINE, 0.6, 90),
        Hoja("El Faro", CINE, 0.5, 5),
        Hoja("El Faro 2009 720p", CINE, 0.4, 1),
        Hoja("El Faro 2010 (2019 Restored) 720p", CINE, 0.4, 1),
        Hoja("El Faro - Open Movie by Estudio Marea.mp4", CINE, 0.13, 1),
        Hoja(
            "El Faro - Third Open Movie by Estudio Marea.mkv",
            CINE,
            0.13,
            1,
        ),
        Hoja("[kad sitio.org] el-faro-2048-stereo.mp4", CINE, 0.07, 1),
        Hoja("1280.El.Faro.x264.aac.mkv", CINE, 0.3, 1),
        Hoja("El Faro II (2015) 1080p", CINE, 1.4, 9),
    ];
    let ficha = con_peliculas("El Faro", &[("El Faro", 2010)]);
    for ficha in [Some(&ficha), None] {
        let e = montar(&hojas, ficha, "el faro", None);
        let filas = filas_de(&e, Clase::Peliculas);
        let suyas: Vec<(&str, Option<u16>, usize)> = filas
            .iter()
            .map(|f| (f.nombre.as_str(), f.año, f.copias.len()))
            .collect();
        assert_eq!(suyas.len(), 2, "{suyas:?}");
        assert_eq!((suyas[0].1, suyas[0].2), (Some(2010), 8), "{suyas:?}");
        assert_eq!(suyas[1].1, Some(2015), "una secuela no es la misma");
    }
}

/// Con dos que se llaman igual, la que no dice el año no se le carga a ninguna.
#[test]
fn dos_peliculas_con_el_mismo_nombre_no_se_juntan() {
    let hojas = [
        Hoja("Marea (1922) 1080p", CINE, 4.0, 30),
        Hoja("Marea 1922 (2010 Restored) 720p", CINE, 2.0, 12),
        Hoja("Marea (2024) 2160p", CINE, 20.0, 400),
        Hoja("Marea 1080p BluRay", CINE, 8.0, 40),
    ];
    let ficha = con_peliculas("Marea", &[("Marea", 2024)]);
    let e = montar(&hojas, Some(&ficha), "marea", None);
    let años: Vec<_> = filas_de(&e, Clase::Peliculas)
        .iter()
        .map(|f| (f.año, f.copias.len()))
        .collect();
    assert_eq!(años, [(Some(1922), 2), (Some(2024), 1), (None, 1)]);
}

#[test]
fn el_año_que_se_pide_va_delante_y_lo_que_no_comparte_nadie_detras() {
    let hojas = [
        Hoja("Marea (1922) 1080p", CINE, 4.0, 30),
        Hoja("Marea (1979) 1080p", CINE, 4.0, 9),
        Hoja("Marea (1950) 1080p", CINE, 4.0, 0),
    ];
    let lecturas: Vec<Lectura> = hojas
        .iter()
        .map(|h| leer(h.0, h.1, Idioma::NoDice))
        .collect();
    let copias: Vec<Copia<'_>> = hojas
        .iter()
        .zip(&lecturas)
        .map(|(h, lectura)| Copia {
            titulo: h.0,
            visible: "Marea",
            lectura,
            categoria: h.1,
            bytes: Some(4_000_000_000),
            quienes: Some(h.3),
            publicada: None,
            programa: None,
            se_puede: true,
            autor: None,
            plataforma: false,
            oficial: false,
            aqui: None,
            nota: 1,
        })
        .collect();
    let años = |pedido: Option<u16>| -> Vec<Option<u16>> {
        let e = ordenar(
            &copias,
            &Pedido {
                consulta: "marea",
                año: pedido,
                nombres: &[],
                ficha: None,
                categoria: None,
                hoy: "2026-12-24",
                acabada: true,
            },
        );
        filas_de(&e, Clase::Peliculas)
            .iter()
            .map(|f| f.año)
            .collect()
    };
    assert_eq!(años(None), [Some(1922), Some(1979), Some(1950)]);
    assert_eq!(años(Some(1979)), [Some(1979), Some(1922), Some(1950)]);
}

/// Cada pista llegaba con el nombre entero del paquete delante.
#[test]
fn de_una_banda_sonora_se_lee_el_disco_y_dentro_sus_pistas() {
    const DISCO: Category = Category::Music;
    let pistas = [
        Hoja(
            "[usenet sitio.org] El Faro (2010) 1080p [Grupo] - El Faro - Original film score/07 - Me voy.mp3",
            DISCO,
            0.007,
            1,
        ),
        Hoja(
            "[usenet sitio.org] El Faro (2010) 1080p [Grupo] - El Faro - Original film score/02 - La playa.mp3",
            DISCO,
            0.004,
            1,
        ),
        Hoja("El Faro (2010) 1080p", CINE, 0.6, 90),
    ];
    let e = montar(&pistas, None, "el faro", None);
    let [disco] = filas_de(&e, Clase::BandaSonora)[..] else {
        panic!("{:?}", e.bloques);
    };
    assert_eq!(disco.nombre, "El Faro - Original film score");
    let suyas: Vec<_> = disco
        .partes
        .iter()
        .map(|p| (p.numero, p.nombre.as_str()))
        .collect();
    assert_eq!(suyas, [(Some(2), "La playa"), (Some(7), "Me voy")]);
    assert_eq!(disco.lo_que_se_baja().len(), 2, "se baja el disco, no una");
    // Con el disco entero, las pistas sueltas no hacen falta.
    let mut con_disco: Vec<Hoja> = pistas.into();
    con_disco.push(Hoja("El Faro: Original Film Score", DISCO, 0.09, 4));
    let e = montar(&con_disco, None, "el faro", None);
    let filas = filas_de(&e, Clase::BandaSonora);
    assert_eq!(filas.len(), 1, "{filas:?}");
    assert!(filas[0].partes.is_empty());
    assert_eq!(filas[0].mejor(), Some(3));
}

#[test]
fn una_cancion_con_su_autor_es_una_obra() {
    const M: Category = Category::Music;
    let hojas = [
        Hoja("musica-Ana-Rios-Canon-in-D-Major.mp3", M, 0.012, 4),
        Hoja(
            "[torrent sitio.org] muestrario-de-ana - Ana_Rios_-_Canon_in_D_Major.mp3",
            M,
            0.012,
            1,
        ),
        Hoja("Ana Rios - Otra cosa.mp3", M, 0.01, 90),
        Hoja("Pachelbel - Canon in D (Side A).mp3", M, 0.02, 9),
    ];
    let e = montar(&hojas, None, "ana rios canon in d", None);
    assert_eq!(e.titulo, "Canon in D Major");
    assert_eq!(e.que_es, "Canción de Ana Rios");
    let [una] = filas_de(&e, Clase::Canciones)[..] else {
        panic!("{:?}", e.bloques);
    };
    assert_eq!(una.copias.len(), 2);
    // «Los diez mejores de…» sigue sin ser la obra.
    assert_eq!(e.menciones.len(), 2);
}

#[test]
fn un_libro_se_encuentra_por_su_titulo_y_quien_lo_firma() {
    const L: Category = Category::Libros;
    let hojas = [
        Hoja("El Faro - Volume 2 - Ana Rios.epub", L, 0.001, 1),
        Hoja("Ana Rios - El Faro, o La marea moderna.epub", L, 0.001, 2),
        Hoja("El Faro; or, The Modern Tide by Ana Rios.epub", L, 0.001, 9),
        Hoja("Ana Rios - El Faro.epub", L, 0.001, 9),
        Hoja("El Faro.pdf", L, 0.002, 3),
        Hoja("Ana Rios - La playa.epub", L, 0.001, 30),
    ];
    let e = montar(&hojas, None, "el faro ana rios", None);
    assert_eq!(e.que_es, "Libro de Ana Rios");
    let filas = filas_de(&e, Clase::Libros);
    let cuantas: Vec<usize> = filas.iter().map(|f| f.copias.len()).collect();
    assert_eq!(cuantas, [4, 1], "el tomo, aparte: {filas:?}");
}

#[test]
fn lo_que_ocupa_tres_megas_no_es_una_pelicula() {
    let hojas = [
        Hoja("El Faro (2010) 1080p.mkv", CINE, 0.6, 9),
        Hoja("El Faro (2010).mp4", CINE, 0.003, 9),
    ];
    let e = montar(&hojas, None, "el faro", None);
    assert_eq!(filas_de(&e, Clase::Peliculas)[0].copias, [0]);
    assert_eq!(filas_de(&e, Clase::Otros)[0].copias, [1]);
}

/// Quién lo ha hecho, la extensión o la máquina no hacen otro juego.
#[test]
fn los_restos_del_nombre_no_hacen_otro_juego() {
    let g = Category::Games;
    let hojas = [
        Hoja("Mar abierto", g, 4.0, 90),
        Hoja("Mar.Abierto.v1.2-GRUPo", g, 4.1, 30),
        Hoja("Mar Abierto INTERNAL-GRUPo", g, 4.2, 20),
        Hoja("Mar.Abierto.v1.1.334.rar", g, 4.3, 10),
        Hoja("Mar Abierto Complete Edition-GRUPo", g, 5.0, 9),
        Hoja("Mar Abierto Complete Edition Nosteam", g, 5.1, 8),
        Hoja("Mar Abierto PS5-Grupo", g, 6.0, 7),
    ];
    let e = montar(&hojas, None, "mar abierto", Some(g));
    let filas = |clase| -> Vec<(String, usize)> {
        let suyos = e.bloques.iter().filter(|b| b.clase == clase);
        suyos
            .flat_map(|b| match &b.cuerpo {
                Cuerpo::Filas(f) => f.clone(),
                Cuerpo::Temporada(_) => Vec::new(),
            })
            .map(|f| (f.nombre, f.copias.len()))
            .collect()
    };
    let juego = filas(Clase::Juego);
    assert_eq!(
        juego.iter().map(|(_, n)| *n).collect::<Vec<_>>(),
        [4, 2],
        "{juego:?}"
    );
    assert!(juego[1].0.ends_with("Complete"), "{juego:?}");
    let otras = filas(Clase::OtrasMaquinas);
    assert_eq!(otras, [("Mar Abierto · PS5".to_owned(), 1)]);
}

#[test]
fn el_numero_de_un_audiolibro_puede_ir_en_su_propio_trozo() {
    let serie = |t: &str| filas::serie_de_libro(t);
    assert_eq!(
        serie("Archivo de Bruma - Book 2 - El mapa azul {Nora Val}.m4b"),
        Some(("Archivo de Bruma".to_owned(), 2))
    );
    // Una canción de un disco no es el quinto libro de nadie.
    assert_eq!(serie("Iria Sanz - 05 - La boya.mp3"), None);
}

/// El sitio que encabeza un nombre no es una serie de libros.
#[test]
fn el_sitio_no_titula_un_bloque() {
    assert_eq!(
        filas::serie_de_libro("[kad sitio.org] El faro 3 - Marea.mp3"),
        Some(("El faro".to_owned(), 3))
    );
}

/// De quien hace cine, una fila por película con el nombre que se le conoce, y no veinte que se llaman como él.
#[test]
fn de_quien_hace_cine_cada_copia_es_una_de_sus_peliculas() {
    let mut ficha = con_peliculas(
        "Lola Marea",
        &[
            ("El faro apagado", 1903),
            ("Olas", 1922),
            ("La otra orilla", 1910),
        ],
    );
    ficha.obras[0].llanos.push(nombre_llano("dark lighthouse"));
    ficha.quien = Some(fichas::Quien {
        tipo: Tipo::Cine,
        nombre: "Lola Marea".to_owned(),
        url: "https://www.wikidata.org/wiki/Q1".to_owned(),
    });
    let hojas = [
        Hoja("Olas (1922) 720p", CINE, 0.4, 4),
        Hoja("The Dark Lighthouse (Lola Marea, 1903) [CiN]", CINE, 0.2, 9),
        Hoja("Dark.Lighthouse.1904.1080p.BluRay", CINE, 0.9, 2),
        // Se llaman igual que una suya, y son de otro año o no se sabe.
        Hoja("Olas 1985 1080p BluRay", CINE, 0.9, 50),
        Hoja("Olas", CINE, 0.9, 50),
        Hoja("Lola Marea Collection 1903-1922 DVDRip", CINE, 4.0, 7),
        Hoja("Lola Marea - Entrevista", Category::Music, 0.1, 3),
        Hoja("Lola Marea en su casa", CINE, 0.1, 0),
        Hoja("Nada que ver (1922) 1080p", CINE, 0.9, 9),
    ];
    let e = montar(&hojas, Some(&ficha), "lola marea", None);
    assert_eq!(
        (e.titulo.as_str(), e.familia),
        ("Lola Marea", Familia::Cine)
    );
    let suyas: Vec<(&str, Option<u16>, usize)> = filas_de(&e, Clase::Peliculas)
        .iter()
        .map(|f| (f.nombre.as_str(), f.año, f.copias.len()))
        .collect();
    assert_eq!(
        suyas[..2],
        [("El faro apagado", Some(1903), 2), ("Olas", Some(1922), 1)],
        "{suyas:?}"
    );
    assert_eq!(suyas.len(), 3, "y la colección: {suyas:?}");
    assert_eq!(e.menciones, [6, 7]);
}

/// «Les Miserables» daba la película y dejaba la novela y la serie debajo de veinte filas.
#[test]
fn si_se_llaman_igual_una_novela_una_pelicula_y_una_serie_salen_las_tres() {
    let mut ficha = publica("El Faro", &[(1, 6, "2020")]);
    let lectura = |tipo, dato: &str| fichas::Lectura {
        id: "Q1".to_owned(),
        tipo,
        nombre: "El Faro".to_owned(),
        dato: dato.to_owned(),
        tambien: None,
    };
    ficha.lecturas = vec![
        lectura(Tipo::Libro, "novela de Lola Marea"),
        lectura(Tipo::Pelicula, "película de 2012"),
        lectura(Tipo::Serie, "serie de televisión de 2020"),
    ];
    let libro = Category::Libros;
    let mut hojas = vec![
        Hoja("El Faro (1935) 720p", CINE, 0.9, 3),
        Hoja("El Faro (2012) 1080p BluRay", CINE, 9.0, 90),
        Hoja("El Faro (2012) 720p", CINE, 4.0, 40),
        Hoja("El Faro 2012 DVDRip", CINE, 0.7, 20),
        Hoja("El Faro S01 1080p WEB", Category::Tv, 9.0, 30),
        Hoja("El Faro S01E01 720p", Category::Tv, 0.9, 10),
        Hoja("El Faro S01E02 720p", Category::Tv, 0.9, 10),
        Hoja("El Faro.epub", libro, 0.001, 9),
        Hoja("El Faro.pdf", libro, 0.002, 5),
        Hoja("El Faro.mobi", libro, 0.001, 2),
    ];
    let e = montar(&hojas, Some(&ficha), "el faro", None);
    assert_eq!(
        e.iguales,
        [Familia::Libro, Familia::Cine, Familia::Serie],
        "{e:#?}"
    );
    assert_eq!(e.que_es, "Libro, película y serie");
    let clases: Vec<Clase> = e.bloques.iter().map(|b| b.clase).collect();
    assert_eq!(
        clases,
        [Clase::Libros, Clase::Peliculas, Clase::Temporada(1)]
    );
    // De las películas, delante la que casi todo el mundo busca.
    assert_eq!(filas_de(&e, Clase::Peliculas)[0].año, Some(2012));
    // Con el año, o en su categoría, ya se sabe cuál.
    assert!(
        montar(&hojas, Some(&ficha), "el faro", Some(CINE))
            .iguales
            .is_empty()
    );
    // Si lo más conocido es también lo que más hay, o casi todo es de una, no se duda.
    ficha.lecturas.rotate_left(1);
    assert!(
        montar(&hojas, Some(&ficha), "el faro", None)
            .iguales
            .is_empty()
    );
    ficha.lecturas.rotate_right(1);
    hojas.extend((0..40).map(|_| Hoja("El Faro (2012) 2160p", CINE, 20.0, 9)));
    assert!(
        montar(&hojas, Some(&ficha), "el faro", None)
            .iguales
            .is_empty()
    );
}

#[test]
fn se_sabe_quien_firma_lo_escriban_como_lo_escriban() {
    let granados = "Enrique Granados";
    for autor in [
        "Enrique Granados",
        "ENRIQUE GRANADOS",
        "Granados, Enrique",
        "Granados, Enrique, 1867-1916, composer",
        "Granados y Campiña, Enrique, 1867-1916",
        "mckee, frank w. ; mckee's orchestra ; granados, enrique",
    ] {
        assert!(autoria::firma(autor, granados), "{autor}");
    }
    for autor in [
        "Granados, Carlos Enrique",
        "Fernández Granados, Enrique, 1867-1920",
        "José Joaquín Granados y Gálvez",
        "Enrique Barroso",
        "Clark, Walter Aaron",
        "",
    ] {
        assert!(!autoria::firma(autor, granados), "{autor}");
    }
    for (titulo, otro) in [
        ("Granados: Goyescas (Intermedio)", false),
        ("Danzas españolas : para piano. Vol. 1 / E. Granados", false),
        ("Alicia de Larrocha plays Granados", false),
        ("Enrique Granados, Andalusa", false),
        ("Escenas poéticas [y] Libro de horas [por] Granados", false),
        ("Lo Que Implica Estar Con Dios Pastor Pablo Granados", true),
        (
            "Enrique Sanchez Granados and Claudia Berenice Jimenez",
            true,
        ),
        ("MIGUE GRANADOS Y ROBERTO MOLDAVSKY", true),
        ("Goyescas.Enrique Granados", false),
        ("En-Enrique Granados 38min.ogg", false),
        ("Goyescas", false),
    ] {
        assert_eq!(autoria::nombra_a_otro(titulo, granados), otro, "{titulo}");
    }
    assert!(autoria::firma(
        "Shelley, Mary Wollstonecraft, 1797-1851",
        "Mary Shelley"
    ));
    assert!(autoria::firma(
        "Mary Wollstonecraft Shelley",
        "Mary Shelley"
    ));
    assert!(autoria::firma(
        "Pérez Galdós, Benito",
        "Benito Pérez Galdós"
    ));
}

/// Lo que se vio el 28-12-2026: al disco se le quitaba su propio nombre, como si fuera el de quien lo toca, y quedaba «Miles
/// Davis (2025)».
#[test]
fn a_un_disco_no_se_le_quita_su_nombre() {
    const M: Category = Category::Music;
    let hojas = [
        Hoja(
            "Miles Davis - Kind Of Blue [1959, 2009 Columbia 88697524922 REM] FLAC 88",
            M,
            0.3,
            97,
        ),
        Hoja("Miles Davis - Kind of Blue (2025) MP3", M, 0.08, 19),
        Hoja("Kind of Blue", M, 0.1, 4),
    ];
    let dato = |id: &str, tipo, dato: &str| fichas::Lectura {
        id: id.to_owned(),
        tipo,
        nombre: "Kind of Blue".to_owned(),
        dato: dato.to_owned(),
        tambien: None,
    };
    let ficha = Ficha {
        nombre: "Kind of Blue".to_owned(),
        lecturas: vec![
            dato("Q283221", Tipo::Disco, "álbum de Miles Davis"),
            dato("Q1741708", Tipo::Artista, "band that plays pop rock"),
        ],
        ..Ficha::default()
    };
    let e = montar(&hojas, Some(&ficha), "kind of blue", Some(M));
    assert_eq!(e.que_es, "Álbum de Miles Davis");
    let nombres: Vec<&str> = e
        .bloques
        .iter()
        .filter_map(|b| match &b.cuerpo {
            Cuerpo::Filas(f) => Some(f),
            Cuerpo::Temporada(_) => None,
        })
        .flatten()
        .map(|f| f.nombre.as_str())
        .collect();
    // Delante, el que dice que es de Miles Davis.
    assert!(nombres[0].starts_with("Miles Davis"), "{nombres:?}");
    for n in nombres {
        assert!(
            n.to_lowercase().starts_with("miles davis - kind of blue") || n == "Kind of Blue",
            "{n}"
        );
    }
}

#[test]
fn un_disco_se_llama_por_quien_lo_hizo_y_su_titulo() {
    for (titulo, nombre) in [
        (
            "Miles Davis - Kind Of Blue [1959, 2009 Columbia 88697524922 REM] FLAC 88",
            Some("Miles Davis - Kind Of Blue"),
        ),
        (
            "Ana Rios - Marea alta (2009) [FLAC]",
            Some("Ana Rios - Marea alta"),
        ),
        (
            "Ana Rios - Marea alta (Live at Montreux) [MP3 320]",
            Some("Ana Rios - Marea alta (Live at Montreux)"),
        ),
        ("Prince - 1999 [FLAC]", Some("Prince - 1999")),
        ("Pink Floyd - Us and Them", Some("Pink Floyd - Us and Them")),
        ("Marea alta [FLAC]", None),
        ("Ana Rios - Marea alta.mp3", None),
        ("Ana Rios - Marea alta/01 - Orilla.flac", None),
    ] {
        assert_eq!(nombre_de_disco(titulo).as_deref(), nombre, "{titulo}");
    }
}
