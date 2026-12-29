use super::*;

struct Caso {
    ruta: String,
    es: String,
    obra: String,
    numero: Option<(u32, u32)>,
    año: Option<u16>,
}

fn casos() -> Vec<Caso> {
    leidos(include_str!("nombres.tsv"))
}

fn leidos(tabla: &str) -> Vec<Caso> {
    tabla
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            let n = |i: usize| c[i].parse::<u32>().ok();
            Caso {
                ruta: format!("/yo/{}", c[0]),
                es: c[1].into(),
                obra: c[2].into(),
                numero: n(3).zip(n(4)),
                año: c[5].parse().ok(),
            }
        })
        .collect()
}

fn pegado(texto: &str) -> String {
    texto.replace(' ', "")
}

/// Nombres como los que hay en un disco de verdad, dichos a mano antes de ver qué salía. Se cuentan los aciertos
/// y, aparte, lo que uniría dos obras distintas, que es lo que no se perdona.
#[test]
fn una_biblioteca_mal_nombrada_se_entiende() {
    examinar(&casos(), 97);
}

/// Los que no se habían visto al ajustarlo.
#[test]
fn con_nombres_nuevos_tambien() {
    examinar(&leidos(include_str!("a-ciegas.tsv")), 85);
}

fn examinar(casos: &[Caso], minimo: usize) {
    let (mut bien, mut fallos, mut mal_unidas) = (0, Vec::new(), Vec::new());
    let mut por_clave: std::collections::HashMap<String, String> = Default::default();
    for c in casos {
        let leida = leer(Path::new(&c.ruta));
        let acierta = match (&leida, c.es.as_str()) {
            (None, "-") => true,
            (Some(l), "S") => {
                let numero = match l.parte {
                    Some(Numero::Episodios {
                        temporada, desde, ..
                    }) => Some((temporada, desde)),
                    Some(Numero::Absoluto { desde, .. }) => Some((0, desde)),
                    _ => None,
                };
                l.parte.is_some() && pegado(&l.llano) == pegado(&c.obra) && numero == c.numero
            }
            (Some(l), "P") => {
                l.parte.is_none() && pegado(&l.llano) == pegado(&c.obra) && l.año == c.año
            }
            _ => false,
        };
        if acierta {
            bien += 1;
        } else {
            fallos.push(format!("{} → {leida:?}", c.ruta));
        }
        if let Some(l) = &leida {
            let clave = format!(
                "{}:{}:{:?}",
                l.parte.is_some(),
                pegado(&l.llano),
                l.año.filter(|_| l.parte.is_none())
            );
            let suya = format!("{}:{}:{:?}", c.es, pegado(&c.obra), c.año);
            let antes = por_clave.entry(clave).or_insert_with(|| suya.clone());
            if *antes != suya {
                mal_unidas.push(format!("{}: {antes} con {suya}", c.ruta));
            }
        }
    }
    println!(
        "{bien} de {}\n{}\nmal unidas:\n{}",
        casos.len(),
        fallos.join("\n"),
        mal_unidas.join("\n")
    );
    assert!(mal_unidas.is_empty(), "{mal_unidas:?}");
    assert!(
        bien * 100 >= casos.len() * minimo,
        "{bien} de {}",
        casos.len()
    );
}

/// Lo que es de la persona no se toma por una obra: su título no puede salir del Mac.
#[test]
fn un_video_de_la_persona_no_es_de_ninguna_obra() {
    let nuevos = leidos(include_str!("a-ciegas.tsv"));
    for c in casos().iter().chain(&nuevos).filter(|c| c.es == "-") {
        assert_eq!(leer(Path::new(&c.ruta)), None, "{}", c.ruta);
    }
}

#[test]
fn con_puntos_y_ano_se_junta_pero_no_se_pregunta() {
    let leida = |r: &str| leer(Path::new(r)).map(|o| (o.llano, o.año, o.publica));
    assert_eq!(
        leida("/yo/Metropolis.1927.mkv"),
        Some(("metropolis".into(), Some(1927), false))
    );
    assert_eq!(
        leida("/yo/Metropolis.1927.x265.mkv"),
        Some(("metropolis".into(), Some(1927), true))
    );
}

#[test]
fn una_temporada_entera_dice_de_que_serie_es() {
    for (vino, titulo, año) in [
        ("Pioneer.One.S01.720p.WEB-GRUPO", "Pioneer One", None),
        (
            "Pioneer.One.2010.S01.720p.WEB-GRUPO",
            "Pioneer One",
            Some(2010),
        ),
    ] {
        let o = de_publicacion(vino).expect("es una serie");
        assert_eq!((o.titulo.as_str(), o.año), (titulo, año));
        assert!(
            matches!(
                o.parte,
                Some(Numero::Temporadas {
                    primera: 1,
                    ultima: 1
                })
            ),
            "{o:?}"
        );
    }
    assert_eq!(de_publicacion("Vacaciones"), None);
}

/// Como llegan de verdad: el título bueno está en la descarga o en su carpeta.
#[test]
fn lo_que_llego_con_el_dice_como_se_llama() {
    let de = |ruta: &str, vino: &str, compania| {
        leer_con(Path::new(ruta), vino, compania).map(|o| (o.titulo, o.año))
    };
    let uindex = "www.UIndex.org    -    Sintel.2010.1080p.WEB.H264-CLASSiCALHD";
    let sintel = Some(("Sintel".to_owned(), Some(2010)));
    for (ruta, compania) in [
        (
            "/d/x/classicalhd-sintel.2010.1080p.web.h264.mkv",
            Compania::Otras,
        ),
        (
            "/d/x/classicalhd-sintel.2010.1080p.web.h264.mkv",
            Compania::Sola,
        ),
        ("/d/x/chd-snt.mkv", Compania::Sola),
        ("/d/x/Sintel.2010.mkv", Compania::Otras),
    ] {
        assert_eq!(de(ruta, uindex, compania), sintel, "{ruta}");
    }
    // Un paquete con varias no le pone su nombre a ninguna.
    let paquete = "Blender.Open.Movies.2006-2012.1080p";
    for (ruta, titulo, año) in [
        (
            "/d/p/Elephants.Dream.2006.1080p.mkv",
            "Elephants Dream",
            2006,
        ),
        ("/d/p/Tears.of.Steel.2012.1080p.mkv", "Tears of Steel", 2012),
    ] {
        assert_eq!(
            de(ruta, paquete, Compania::Otras),
            Some((titulo.into(), Some(año)))
        );
    }
    assert_eq!(de("/d/p/chd-snt.mkv", paquete, Compania::Otras), None);
    // Unas siglas guardan sus puntos, y se llaman igual que sin ellos.
    let siglas = "/d/M.A.S.H. (1970)/MASH.(1970).[DVDRip].mkv";
    assert_eq!(
        de(siglas, "M.A.S.H. (1970)", Compania::Sola),
        Some(("M.A.S.H".into(), Some(1970)))
    );
    // Se llama como su carpeta. Un vídeo de la persona, con otra que solo lleva un año, sigue siendo suyo.
    assert_eq!(
        de(
            "/yo/Sintel (2010)/sintel.mkv",
            "Sintel (2010)",
            Compania::Otras
        ),
        sintel
    );
    assert_eq!(
        de("/yo/Boda 2019/boda.mp4", "Boda 2019", Compania::Otras),
        None
    );

    // De una serie, el nombre de fuera y el episodio del archivo.
    let o = leer_con(
        Path::new("/d/s/grupo-pioneer.one.s01e03.720p.mkv"),
        "Pioneer.One.S01.720p.WEB-GRUPO",
        Compania::Otras,
    )
    .expect("es un episodio");
    assert_eq!(o.titulo, "Pioneer One");
    assert!(
        matches!(
            o.parte,
            Some(Numero::Episodios {
                temporada: 1,
                desde: 3,
                ..
            })
        ),
        "{o:?}"
    );
}

#[test]
fn la_carpeta_en_la_que_llego() {
    fn de(r: &str) -> Option<&str> {
        carpeta_de_llegada(Path::new(r))?.file_name()?.to_str()
    }
    assert_eq!(de("/d/Sintel.2010/sintel.mkv"), Some("Sintel.2010"));
    assert_eq!(de("/d/Sintel.2010/Sample/sample.mkv"), Some("Sintel.2010"));
    assert_eq!(de("/d/Montreux/CD1/01.flac"), Some("Montreux"));
    assert_eq!(de("/d/Montreux/Disc 2/01.flac"), Some("Montreux"));
    assert_eq!(de("/d/Silo/Season 2/03.mkv"), Some("Silo"));
    assert_eq!(de("/d/Películas/Sintel.mkv"), None);
}
