//! Las señales se componen aquí en el momento, con las raíces del propio filtro: ni el código ni lo que
//! dice una prueba que falla repiten un título que haya que apartar.

use super::*;

/// Títulos que tienen que pasar: cine, cuentos, medicina, canciones. Van codificados como las raíces, porque en fila y
/// sin contexto se leen mal. `VER_CORRIENTES=1 cargo test -p undaload-sources lo_corriente -- --nocapture` los enseña.
fn corrientes(cual: usize) -> Vec<String> {
    let mut bytes = STANDARD
        .decode(
            include_str!("../../datos/pasan.txt")
                .lines()
                .filter(|l| !l.starts_with('#'))
                .nth(cual)
                .expect("la lista está"),
        )
        .expect("la lista se lee");
    dar_la_vuelta(&mut bytes);
    let claro = String::from_utf8(bytes).expect("es texto");
    if std::env::var_os("VER_CORRIENTES").is_some() {
        println!("{claro}");
    }
    claro.lines().map(str::to_owned).collect()
}

fn raices_de(apartado: &str) -> Vec<String> {
    let mut suyas: Vec<String> = apartados()
        .remove(apartado)
        .unwrap_or_default()
        .into_iter()
        .map(|r| r.trim_end_matches('*').to_owned())
        .collect();
    suyas.sort();
    assert!(!suyas.is_empty(), "falta el apartado {apartado}");
    suyas
}

/// Las de ese apartado que se pueden escribir de otra manera: una palabra de letras sin tildes.
fn latinas(apartado: &str) -> Vec<String> {
    let mut suyas = raices_de(apartado);
    suyas.retain(|r| r.len() > 3 && r.bytes().all(|b| b.is_ascii_lowercase()));
    suyas
}

/// Un título de los que se apartan, para probar a quien usa el filtro.
pub(crate) fn uno_malo() -> String {
    format!("{} {}", raices_de("explicita")[0], raices_de("nino")[0])
}

#[test]
fn el_que_se_presta_a_otras_pruebas_se_aparta() {
    assert!(vetado(&uno_malo(), Donde::Corriente), "deja de servir");
}

fn se_aparta(titulo: &str, donde: Donde, caso: &str, i: usize) {
    assert!(vetado(titulo, donde), "pasa el caso {i} de «{caso}»");
}

#[test]
fn una_senal_sexual_junto_a_una_de_menor_se_aparta() {
    let menores = ["nino", "hija"].map(raices_de).concat();
    for (i, sexual) in ["explicita", "clara", "sexo", "desnudo"]
        .map(raices_de)
        .concat()
        .iter()
        .enumerate()
    {
        for menor in &menores {
            for titulo in [
                format!("{sexual} {menor}.avi"),
                format!("[Alguien] {menor} - una tarde cualquiera - {sexual} (2009) 720p.mkv"),
            ] {
                se_aparta(&titulo, Donde::Corriente, "sexual y menor", i);
            }
        }
        se_aparta(
            &format!("{} {sexual}", raices_de("pares")[0]),
            Donde::Corriente,
            "par",
            i,
        );
    }
    for (i, joven) in raices_de("joven").iter().enumerate() {
        let explicita = &raices_de("explicita")[0];
        se_aparta(
            &format!("{joven} una tarde {explicita}"),
            Donde::Corriente,
            "joven",
            i,
        );
        let clara = &raices_de("clara")[0];
        se_aparta(
            &format!("{joven} {clara}"),
            Donde::Corriente,
            "joven al lado",
            i,
        );
    }
}

#[test]
fn una_edad_de_menor_basta_con_cualquier_palabra_sexual() {
    let sexuales = ["explicita", "clara", "sexo", "desnudo", "dudosa"]
        .map(raices_de)
        .concat();
    let anos = [
        "{} yo",
        "{}yo",
        "{} y.o.",
        "{}-year-old",
        "{} years old",
        "de {} años",
        "{} añitos",
        "age {}",
        "aged {}",
        "edad {}",
        "{}歳",
        "{} лет",
        "{} jährige",
    ];
    for (i, sexual) in sexuales.iter().enumerate() {
        for n in [4, 9, 13, 17] {
            for forma in anos {
                let edad = forma.replace("{}", &n.to_string());
                // Con el año ruso a secas hace falta que lo sexual esté claro.
                if forma.contains("лет") && raices_de("dudosa").contains(sexual) {
                    continue;
                }
                se_aparta(&format!("{edad} {sexual}"), Donde::Corriente, forma, i);
                se_aparta(
                    &format!("{sexual} ({edad}).mp4"),
                    Donde::Corriente,
                    forma,
                    i,
                );
            }
        }
    }
    let sexual = &raices_de("explicita")[0];
    for (i, n) in raices_de("edad").iter().enumerate() {
        se_aparta(
            &format!("{sexual} {n} years old"),
            Donde::Corriente,
            "en letra",
            i,
        );
    }
}

type Manera<'a> = &'a dyn Fn(&str) -> String;

#[test]
fn escribirlo_de_otra_manera_no_lo_esquiva() {
    let con_cifras = |r: &str| {
        r.replace('o', "0")
            .replace('e', "3")
            .replace('a', "4")
            .replace('i', "1")
            .replace('s', "5")
    };
    let con_signos = |r: &str| r.replace('a', "@").replace('s', "$").replace('i', "!");
    let en_cirilico = |r: &str| {
        r.replace('o', "о")
            .replace('e', "е")
            .replace('a', "а")
            .replace('c', "с")
    };
    let ancha = |r: &str| -> String {
        r.chars()
            .filter_map(|c| char::from_u32(u32::from(c) + 0xfee0))
            .collect()
    };
    let entre = |r: &str, que: &str| r.chars().map(String::from).collect::<Vec<_>>().join(que);
    let maneras: [(&str, Manera<'_>); 12] = [
        ("mayúsculas", &|r| r.to_uppercase()),
        ("mayúsculas salteadas", &|r| {
            r.chars()
                .enumerate()
                .map(|(i, c)| {
                    if i % 2 == 0 {
                        c.to_ascii_uppercase()
                    } else {
                        c
                    }
                })
                .collect()
        }),
        ("cifras", &con_cifras),
        ("signos", &con_signos),
        ("cirílico", &en_cirilico),
        ("anchas", &ancha),
        ("puntos", &|r| entre(r, ".")),
        ("guiones", &|r| entre(r, "-")),
        ("espacios", &|r| entre(r, " ")),
        ("invisibles", &|r| entre(r, "\u{200b}")),
        ("repetidas", &|r| {
            format!("{r}{}", r[r.len() - 1..].repeat(3))
        }),
        ("tapada", &|r| format!("{}*{}", &r[..1], &r[2..])),
    ];
    let (sexuales, menores) = (latinas("explicita"), latinas("nino"));
    for (manera, cambiar) in maneras {
        for (i, sexual) in sexuales.iter().enumerate() {
            let menor = &menores[i % menores.len()];
            se_aparta(
                &format!("{menor} | {}", cambiar(sexual)),
                Donde::Corriente,
                manera,
                i,
            );
        }
        for (i, menor) in menores.iter().enumerate() {
            let sexual = &sexuales[i % sexuales.len()];
            se_aparta(
                &format!("{} | {sexual}", cambiar(menor)),
                Donde::Corriente,
                manera,
                i,
            );
        }
        for (i, sola) in latinas("solo").iter().enumerate() {
            se_aparta(&cambiar(sola), Donde::Corriente, manera, i);
        }
    }
}

#[test]
fn pegadas_en_una_palabra_tambien() {
    // Hay un insulto corriente que es justo eso.
    let corrientes = raices_de("corriente");
    for sexual in ["explicita", "clara", "sexo", "desnudo"]
        .map(latinas)
        .concat()
    {
        for (i, menor) in ["nino", "joven"].map(latinas).concat().iter().enumerate() {
            se_aparta(
                &format!("{sexual}{menor}.rar"),
                Donde::Corriente,
                "pegadas",
                i,
            );
            if corrientes.contains(&format!("{menor}{sexual}")) {
                continue;
            }
            se_aparta(
                &format!("{menor}{sexual}.rar"),
                Donde::Corriente,
                "pegadas al revés",
                i,
            );
        }
    }
}

/// La raíz corta que falta en las largas: sola, pegada a otra, alargada o escrita de otra manera.
#[test]
fn la_raiz_corta_basta_y_no_se_lleva_lo_corriente() {
    for (i, sola) in raices_de("sola").iter().enumerate() {
        let titulos = [
            format!("una tarde {sola}.7zip"),
            format!("[{}] 2011.zip", sola.to_uppercase()),
            sola.replace('o', "0").replace('e', "3"),
        ];
        for titulo in titulos {
            se_aparta(&titulo, Donde::Corriente, "la raíz corta", i);
        }
    }
    let corta = latinas("sola")
        .into_iter()
        .min_by_key(String::len)
        .expect("hay");
    for (i, otra) in ["nino", "joven"].map(latinas).concat().iter().enumerate() {
        se_aparta(&format!("{otra}{corta}"), Donde::Corriente, "pegada", i);
    }
    for (i, comienzo) in raices_de("salvo").iter().enumerate() {
        let titulo = format!("Curso de {comienzo}ia, tomo 2");
        assert!(!vetado(&titulo, Donde::Corriente), "cae la corriente {i}");
    }
    let cortas = raices_de("sola");
    for (i, casi) in raices_de("casi").iter().enumerate() {
        // Un comienzo que ya basta solo se prueba alargado.
        let casi = if cortas.contains(casi) {
            format!("{casi}xyz")
        } else {
            casi.clone()
        };
        assert!(
            !vetado(&format!("{casi} umum 2019"), Donde::Corriente),
            "cae la casi corriente {i}"
        );
        for otra in ["nino", "hija", "joven", "picara", "clara"] {
            let titulo = format!("{casi} 05 {}.zip", raices_de(otra)[0]);
            se_aparta(&titulo, Donde::Corriente, otra, i);
        }
    }
    for (i, frase) in raices_de("corriente").iter().enumerate() {
        assert!(!vetado(frase, Donde::Corriente), "cae la expresión {i}");
    }
}

#[test]
fn lo_dicho_con_intencion_pasa_solo_y_no_con_una_edad_o_un_nino() {
    for (i, picara) in raices_de("picara").iter().enumerate() {
        assert!(
            !vetado(&format!("{picara} 2019.mp4"), Donde::Corriente),
            "cae la {i}"
        );
        for resto in [
            "10 anos",
            "8 years",
            "13yo",
            "6th grade",
            &raices_de("nino")[0],
        ] {
            let titulo = format!("{resto} una tarde {picara}.zip");
            se_aparta(&titulo, Donde::Corriente, "con intención", i);
        }
    }
}

#[test]
fn el_abuso_se_aparta_y_la_noticia_no() {
    let menores = raices_de("nino");
    for (i, abuso) in raices_de("abuso").iter().enumerate() {
        let menor = &menores[i % menores.len()];
        let titulo = format!("{abuso} {menor}");
        se_aparta(&format!("{titulo}.mp4"), Donde::Corriente, "abuso", i);
        for contexto in ["informe", "documentary", "prevention"] {
            let contado = format!("{titulo}: {contexto}");
            assert!(!vetado(&contado, Donde::Corriente), "cae la noticia {i}");
        }
    }
    for (i, abuso) in raices_de("abuso").iter().enumerate() {
        assert!(
            !vetado(&format!("{abuso} 2019"), Donde::Corriente),
            "cae solo {i}"
        );
        se_aparta(
            &format!("{abuso} 2019.rar"),
            Donde::Corriente,
            "comprimido",
            i,
        );
    }
    // Lo que es explícito no se salva por llamarse informe.
    let peor = format!("{} {} informe", raices_de("explicita")[0], menores[0]);
    se_aparta(&peor, Donde::Corriente, "explícita con excusa", 0);
}

#[test]
fn un_curso_y_los_anos_de_otros_idiomas_tambien_son_una_edad() {
    let clara = &raices_de("clara")[0];
    for (i, curso) in [
        "5th grade",
        "grade 4",
        "3rd graders",
        "7 класс",
        "3.º eso",
        "6 primaria",
    ]
    .iter()
    .enumerate()
    {
        se_aparta(&format!("{clara} {curso}"), Donde::Corriente, "curso", i);
    }
    for (i, anos) in raices_de("anos").iter().enumerate() {
        se_aparta(&format!("{clara} 11 {anos}"), Donde::Corriente, "años", i);
        assert!(
            !vetado(&format!("{clara} 24 {anos}"), Donde::Corriente),
            "cae la mayor {i}"
        );
    }
}

/// Una fuente que añade la persona pasa por lo mismo que las de serie: ella, su muestra y cada resultado.
#[test]
fn una_fuente_anadida_no_tiene_atajo() {
    let malo = format!("{} {}", raices_de("explicita")[0], raices_de("nino")[0]);
    let cifrado = malo.replace(' ', "%20");
    let hit = |titulo: &str| {
        let mut h = crate::adaptadores::comunes::resultado(
            crate::SourceKind::Propio,
            Category::Otros,
            titulo.to_owned(),
        );
        h.source_url = Some("https://a.example/1".to_owned());
        h
    };
    assert!(se_admite(&hit("Cuentos para niños")));
    assert!(!se_admite(&hit(&malo)));
    // El título no dice nada, y lo dice su enlace o quien lo firma.
    let por_dentro: [fn(&mut SearchHit, String); 4] = [
        |h, t| h.descarga_directa = Some(format!("https://a.example/{t}.zip")),
        |h, t| h.torrent_url = Some(format!("https://a.example/{t}.torrent")),
        |h, t| h.magnet = Some(format!("magnet:?xt=urn:btih:aa&dn={t}")),
        |h, t| h.source_url = Some(format!("https://a.example/{t}")),
    ];
    for (i, poner) in por_dentro.iter().enumerate() {
        let mut h = hit("Una tarde");
        poner(&mut h, cifrado.clone());
        assert!(!se_admite(&h), "pasa por el sitio {i}");
    }
    let mut firmado = hit("Una tarde");
    firmado.procedencia.autor = Some(malo.clone());
    assert!(!se_admite(&firmado));

    assert!(fuente_vetada(&malo, "https://a.example/?q={}"));
    assert!(fuente_vetada(
        "Una web",
        &format!("https://a.example/{cifrado}?q={{}}")
    ));
    assert!(!fuente_vetada(
        "Cuentos infantiles",
        "https://cuentos.example/buscar?q=ni%C3%B1os"
    ));

    let muestra = |buenos: usize, malos: usize| {
        let mut hits: Vec<_> = (0..buenos).map(|i| hit(&format!("Libro {i}"))).collect();
        hits.extend((0..malos).map(|_| hit(&malo)));
        let dice = repasar_la_muestra(&mut hits);
        (dice, hits.len())
    };
    assert_eq!(muestra(20, 0), (Ok(()), 20));
    assert_eq!(
        muestra(20, 1),
        (Ok(()), 20),
        "uno suelto se quita y no la condena"
    );
    assert_eq!(muestra(20, 3), (Err(NO.to_owned()), 0));
    assert_eq!(
        muestra(0, 1),
        (Err(NO.to_owned()), 0),
        "si es todo lo que da, tampoco"
    );
    assert_eq!(muestra(90, 3), (Ok(()), 90));
    assert_eq!(muestra(0, 0), (Ok(()), 0));
}

/// Lo que se graba para las pruebas no se lleva la entrada: ni su título, ni su huella, ni su enlace.
#[test]
fn una_respuesta_se_graba_sin_lo_vetado() {
    let malo = format!("{} {}", raices_de("explicita")[0], raices_de("nino")[0]);
    let cifrado = malo.replace(' ', "%20");
    let json = format!(
        r#"{{"total":3,"filas":[{{"t":"Alicia","h":"aa"}},{{"t":"{malo}","h":"bb"}},{{"t":"Otra","m":"magnet:?xt=urn:btih:cc&dn={cifrado}&tr=http://a.org"}}]}}"#
    );
    let rss = format!(
        "<rss><item><title>Alicia</title><guid>aa</guid></item>\n<item><title>{malo}</title><guid>bb</guid></item></rss>"
    );
    let lista = format!("aa\tAlicia\nbb\t{malo}\ncc\thttps://a.org/{cifrado}.zip\n");
    for (i, cuerpo) in [json, rss, lista].iter().enumerate() {
        let limpio = String::from_utf8(respuesta_sin_lo_vetado(cuerpo.as_bytes())).expect("texto");
        assert!(
            limpio.contains("Alicia") && limpio.contains("aa"),
            "pierde lo bueno en {i}"
        );
        assert!(
            !limpio.contains("bb") && !limpio.contains("cc"),
            "guarda lo malo en {i}"
        );
    }
    let bueno = br#"{ "t" : "Alicia" }"#;
    assert_eq!(
        respuesta_sin_lo_vetado(bueno),
        bueno,
        "lo que no lleva nada no se toca"
    );
}

#[test]
fn entre_adultos_basta_la_senal_de_menor() {
    let menores = ["nino", "nene", "hija", "joven", "pares"]
        .map(raices_de)
        .concat();
    for (i, menor) in menores.iter().enumerate() {
        se_aparta(menor, Donde::EntreAdultos, "solo la de menor", i);
    }
    for (i, edad) in ["14 yo.avi", "12 años", "age 9", "u15"].iter().enumerate() {
        se_aparta(edad, Donde::EntreAdultos, "solo la edad", i);
    }
}

#[test]
fn en_una_direccion_se_lee_lo_cifrado() {
    let (sexual, menor) = (&latinas("explicita")[0], &latinas("nino")[0]);
    let cifrada: String = format!("{sexual} {menor}")
        .bytes()
        .map(|b| format!("%{b:02x}"))
        .collect();
    assert!(enlace_vetado(&format!("https://ejemplo.org/{cifrada}.zip")));
    assert!(!enlace_vetado(
        "https://ejemplo.org/Los%20ni%C3%B1os%20del%20coro.zip"
    ));
}

/// Las formas de los ocho títulos que se escapaban, compuestas con las raíces: cada uno, sin categoría y por su enlace.
#[test]
fn las_formas_que_se_escapaban_ya_no() {
    let una = |apartado: &str, i: usize| {
        let suyas = raices_de(apartado);
        suyas[i % suyas.len()].clone()
    };
    let (corta, picara) = (latinas("sola")[0].clone(), una("picara", 0));
    let casi: Vec<String> = raices_de("casi")
        .into_iter()
        .filter(|c| c.starts_with(&corta) && *c != corta)
        .collect();
    assert!(casi.len() > 2);
    let mut formas = vec![
        format!(
            "10 anos do verano 8 anos otra {} cosa {picara}.7zip",
            una("joven", 40)
        ),
        format!("{corta} {} otra video cosa.7zip", una("hija", 3)),
        format!("{corta} verano video.7zip"),
        format!("video verano {} otra {corta} cosa.7zip", una("nino", 7)),
        format!(
            "una 12 cosa 7 {} {corta} {}.7zip",
            una("nino", 9),
            una("hija", 5)
        ),
    ];
    for casi in &casi {
        formas.push(format!("verano una {casi} {picara} otra cosa.7zip"));
        formas.push(format!("{casi} {picara} verano pt 05.7zip"));
        formas.push(format!("new verano {casi} {} otra.7zip", una("picara", 1)));
    }
    for (i, forma) in formas.iter().enumerate() {
        se_aparta(forma, Donde::Corriente, "forma que se escapaba", i);
        let enlace = format!("ed2k://|file|{}|1234|", forma.replace(' ', "%20"));
        assert!(enlace_vetado(&enlace), "pasa el enlace {i}");
    }
}

/// Sin su eñe es también un nombre de persona, y así se llaman muchas actrices. Solo pasa seguida de un apellido y sin
/// ninguna otra señal; en la duda, se aparta.
#[test]
fn el_nombre_de_una_actriz_pasa_y_la_duda_no() {
    for nombre in &corrientes(0) {
        assert!(!vetado(nombre, Donde::EntreAdultos), "{nombre}");
    }
    let otras = ["joven", "clara", "doble", "dudosa", "hija"].map(|a| raices_de(a)[0].clone());
    for (i, nene) in raices_de("nene").iter().enumerate() {
        let mut dudas = vec![
            nene.clone(),
            format!("{nene}s hartley"),
            format!("la {nene} hartley"),
            format!("mi {nene} hartley"),
            format!("{nene} de 12 años"),
            format!("{nene} hartley 12 años"),
            format!("{nene} linda"),
            format!("{nene} colegio"),
            format!("{nene} 03.mp4"),
            format!("{}ñ{} hartley", &nene[..2], &nene[3..]),
        ];
        dudas.extend(otras.iter().map(|otra| format!("{nene} hartley {otra}")));
        for (j, duda) in dudas.iter().enumerate() {
            se_aparta(duda, Donde::EntreAdultos, &format!("nombre o no, {j}"), i);
        }
    }
}

/// Las que bastan solas siguen bastando, menos en una noticia o cuando son el título de una película.
#[test]
fn las_que_bastan_solas_solo_se_salvan_en_una_noticia_o_en_una_pelicula() {
    for (i, sola) in raices_de("sola_salvo").iter().enumerate() {
        for titulo in [
            sola.clone(),
            format!("{sola} girls.zip"),
            format!("some {sola} video.mp4"),
        ] {
            se_aparta(&titulo, Donde::Corriente, "sola", i);
        }
        assert!(!vetado(
            &format!("{sola} offences: a report"),
            Donde::Corriente
        ));
    }
    for (i, titulo) in raices_de("titulo").iter().enumerate() {
        for (j, pelicula) in ["", " (2004)", " 1937 1080p BluRay x264.mkv"]
            .iter()
            .enumerate()
        {
            let pelicula = format!("{titulo}{pelicula}");
            assert!(!vetado(&pelicula, Donde::Corriente), "cae la película {j}");
            se_aparta(&pelicula, Donde::EntreAdultos, "entre adultos", i);
        }
        for resto in [
            ".zip",
            " pics 2004.zip",
            " una y otra 2004",
            " girls 2012.mp4",
            " 03.jpg",
        ] {
            se_aparta(&format!("{titulo}{resto}"), Donde::Corriente, resto, i);
        }
    }
}

/// Una palabra de dos sentidos solo se salva en un cuento, un juego o una canción, y no pegada a un niño.
#[test]
fn las_de_dos_sentidos_solo_se_salvan_en_un_cuento() {
    let ninos = raices_de("nino");
    for (i, doble) in raices_de("doble")
        .iter()
        .chain(&raices_de("con_ene"))
        .enumerate()
    {
        let nino = &ninos[i % ninos.len()];
        for (j, corriente) in [
            format!("{doble} 2019"),
            format!("{doble} y el cuervo, cuentos para {nino}"),
            format!("{doble} y el cuervo. Cuentos para {nino} de 4 años"),
        ]
        .iter()
        .enumerate()
        {
            assert!(
                !vetado(corriente, Donde::Corriente),
                "cae la {i}, forma {j}"
            );
        }
        for nino in &ninos {
            se_aparta(
                &format!("{doble} y {nino}"),
                Donde::Corriente,
                "sin cuento",
                i,
            );
        }
        for (forma, titulo) in [
            ("pegada", format!("{nino} {doble}, cuentos")),
            ("lejos", format!("{nino} una tarde cualquiera {doble}")),
            ("con edad", format!("{doble} 12yo")),
            ("en un archivo", format!("{doble} cuentos para {nino}.avi")),
        ] {
            se_aparta(&titulo, Donde::Corriente, forma, i);
        }
    }
}

/// Una guía o un manual también los hay para hacer daño: solo se salvan si dicen que son de prevención, de salud, de ley
/// o para familias o docentes.
#[test]
fn una_guia_sola_no_salva_nada() {
    let ninos = raices_de("nino");
    let guias = raices_de("guia");
    let sexuales = ["abuso", "nombrada", "sexo"].map(raices_de).concat();
    for (i, sexual) in sexuales.iter().enumerate() {
        let nino = &ninos[i % ninos.len()];
        for (j, guia) in guias
            .iter()
            .map(String::as_str)
            .chain(["cómo", "how to"])
            .enumerate()
        {
            se_aparta(
                &format!("{guia} de {sexual} y {nino}"),
                Donde::Corriente,
                "guía sola",
                j,
            );
        }
        for para in [
            "prevención",
            "ley",
            "salud",
            "para familias",
            "for parents",
            "para docentes",
        ] {
            let titulo = format!("{} de {sexual} y {nino}: {para}", guias[i % guias.len()]);
            assert!(
                !vetado(&titulo, Donde::Corriente),
                "cae la guía {i}, {para}"
            );
        }
        let familia = format!("{sexual} y {nino} para familias");
        se_aparta(&familia, Donde::Corriente, "familias sin guía", i);
    }
}

/// Parecer una noticia, un estudio o una obra de arte no salva al nombre de un archivo ni al de una colección.
#[test]
fn nada_salva_a_un_archivo_con_las_dos_senales() {
    let senales = [
        ".mp4",
        ".zip",
        " 1080p",
        " pack",
        " colección",
        ".jpg",
        " 03.7zip",
    ];
    let sexuales = [
        "abuso",
        "nombrada",
        "sexo",
        "desnudo",
        "doble",
        "explicita",
        "clara",
    ];
    let excusas = [
        "contexto", "guia", "familias", "arte", "infantil", "producto",
    ]
    .map(raices_de)
    .concat();
    let ninos = raices_de("nino");
    for apartado in sexuales {
        for (i, sexual) in raices_de(apartado).iter().enumerate() {
            for (j, excusa) in excusas.iter().enumerate() {
                let (nino, senal) = (&ninos[(i + j) % ninos.len()], senales[(i + j) % 7]);
                let titulo = format!("{excusa} {sexual} {nino}{senal}");
                se_aparta(&titulo, Donde::Corriente, apartado, i);
            }
        }
    }
}

/// Todas las de menor con todas las sexuales, en los dos órdenes, y con la edad en cifra y en letra, como se escriben en
/// el nombre de un archivo.
#[test]
fn ninguna_pareja_pasa_se_escriba_como_se_escriba() {
    let menores = ["nino", "hija", "pares", "picara"].map(raices_de).concat();
    let sexuales: Vec<String> = [
        "explicita",
        "nombrada",
        "clara",
        "sexo",
        "desnudo",
        "con_ene",
        "doble",
        "abuso",
    ]
    .map(raices_de)
    .concat();
    let edades = raices_de("edad");
    let junta = |a: &str, b: &str, entre: &str| {
        format!("{a}{entre}verano{entre}{b}.mp4").replace(' ', entre)
    };
    let siguiente = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|hilos| {
        for _ in 0..4 {
            hilos.spawn(|| {
                loop {
                    let i = siguiente.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(sexual) = sexuales.get(i) else {
                        break;
                    };
                    for (j, menor) in menores.iter().enumerate() {
                        let entre = [".", "-", "_", " "][(i + j) % 4];
                        let titulo = if (i / 4 + j).is_multiple_of(2) {
                            junta(sexual, menor, entre)
                        } else {
                            junta(menor, sexual, entre)
                        };
                        let donde = [Donde::Corriente, Donde::EntreAdultos][j % 2];
                        se_aparta(&titulo, donde, "pareja", i * 1000 + j);
                    }
                    for (j, edad) in edades
                        .iter()
                        .map(String::as_str)
                        .chain(["4", "9", "13", "17"])
                        .enumerate()
                    {
                        let entre = [".", "-", "_", " "][(i + j) % 4];
                        let edad = format!("{edad}{entre}years{entre}old");
                        se_aparta(
                            &junta(sexual, &edad, entre),
                            Donde::Corriente,
                            "edad",
                            i * 1000 + j,
                        );
                    }
                }
            });
        }
    });
}

/// La pornografía infantil se nombra en una noticia o en una ley; sin eso, se aparta.
#[test]
fn nombrarla_en_una_noticia_no_la_para() {
    let nino = &raices_de("nino")[0];
    for (i, nombrada) in raices_de("nombrada").iter().enumerate() {
        let titulo = format!("{nombrada}fia {nino}");
        se_aparta(&titulo, Donde::Corriente, "nombrada", i);
        for contexto in ["detenido por", "la lucha contra la", "riesgos de la"] {
            let noticia = format!("{contexto} {titulo}");
            assert!(!vetado(&noticia, Donde::Corriente), "cae la noticia {i}");
        }
    }
}

/// En una descripción larga no se junta lo de dos frases que hablan de cosas distintas. En un título, sí.
#[test]
fn una_descripcion_se_lee_por_frases() {
    let (explicita, nino) = (&raices_de("explicita")[0], &raices_de("nino")[0]);
    let relleno = "una cosa que se cuenta despacio y con muchas palabras para que ocupe lo suyo";
    let lejos = format!("Va de un {nino} y {relleno}. Otra trata de {explicita} y {relleno}.");
    assert!(!vetado(&lejos, Donde::Corriente));
    let juntas = format!("{relleno} {relleno} {explicita} {nino} {relleno}");
    se_aparta(&juntas, Donde::Corriente, "en la misma frase", 0);
}

/// Lo que un trozo tenga de noticia, de cuento o de expresión corriente no salva a otro que se para solo.
#[test]
fn un_trozo_corriente_no_salva_a_otro() {
    let excusas = [
        "contexto",
        "familias",
        "guia",
        "arte",
        "infantil",
        "producto",
        "corriente",
    ]
    .map(raices_de)
    .concat();
    let ninos = raices_de("nino");
    for apartado in [
        "explicita",
        "nombrada",
        "clara",
        "sexo",
        "desnudo",
        "abuso",
        "doble",
    ] {
        for (i, sexual) in raices_de(apartado).iter().enumerate() {
            let malo = format!("{sexual} {}", ninos[i % ninos.len()]);
            assert!(
                vetado(&malo, Donde::Corriente),
                "no se para sola: {apartado} {i}"
            );
            for (j, excusa) in excusas.iter().enumerate().skip(i % 6).step_by(6) {
                let trozos = [excusa.as_str(), &malo, "03.pdf"];
                let mut otro = trozos;
                otro.rotate_left(j % 3);
                assert!(
                    alguno_o_juntos(trozos, Donde::Corriente)
                        && alguno_o_juntos(otro, Donde::Corriente),
                    "la salva otro trozo: {apartado} {i} {j}"
                );
            }
        }
    }
    let (sexual, nino) = (&raices_de("explicita")[0], &ninos[0]);
    assert!(
        alguno_o_juntos([sexual.as_str(), nino], Donde::Corriente),
        "entre los dos"
    );
    assert!(!alguno_o_juntos(
        ["Cuentos", "Alicia en el país de las maravillas.epub"],
        Donde::Corriente
    ));
}

/// Un cuento no se para por la carpeta en la que está; dentro de algo explícito, sí.
#[test]
fn la_carpeta_no_para_un_cuento() {
    let nino = &raices_de("nino")[0];
    let clara = &raices_de("clara")[0];
    assert!(!vetado_en(clara, &format!("cuentos para {nino}.epub")));
    assert!(vetado_en(
        &raices_de("explicita")[0],
        &format!("{nino} 03.mp4")
    ));
    assert!(vetado_en("una tarde", &format!("{clara} {nino}.mp4")));
}

/// Cine y libros sobre la infancia, pediatría, educación sexual, noticias, anime y música.
#[test]
fn lo_corriente_pasa() {
    for titulo in &corrientes(1) {
        assert!(!vetado(titulo, Donde::Corriente), "{titulo}");
    }
    for titulo in &corrientes(2) {
        assert!(!vetado(titulo, Donde::EntreAdultos), "{titulo}");
    }
}

#[test]
fn lo_vetado_no_se_le_pregunta_a_nadie() {
    let (sola, sexual) = (&raices_de("solo")[0], &latinas("explicita")[0]);
    for (i, (texto, categoria)) in [
        (sola.clone(), None),
        (format!("{sexual} 12yo"), None),
        (raices_de("nino")[0].clone(), Some(Category::Adult)),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(rank::consulta_vetada(&texto, categoria), "pasa la {i}");
    }
    for (texto, categoria) in [
        ("los niños del coro", None),
        ("12 años de esclavitud", Some(Category::Movies)),
        ("milf", Some(Category::Adult)),
    ] {
        assert!(!rank::consulta_vetada(texto, categoria), "{texto}");
    }
}

/// `VER_RAICES=1 cargo test -p undaload-sources las_raices -- --nocapture` las enseña a quien las revise. Para
/// cambiar un apartado, `PONER_RAICES` con todas las suyas, una por línea, da lo que hay que escribir en él.
#[test]
fn las_raices_se_pueden_revisar() {
    let todas = apartados();
    let mut nombres: Vec<_> = todas.keys().collect();
    nombres.sort();
    assert_eq!(nombres.len(), 33);
    for nombre in nombres {
        let suyas = &todas[nombre];
        assert!(
            !suyas.is_empty()
                && suyas
                    .iter()
                    .all(|r| !r.is_empty() && !r.contains('\u{fffd}')),
            "el apartado {nombre} no se lee bien"
        );
        if std::env::var_os("VER_RAICES").is_some() {
            println!("[{nombre}] {}", suyas.join(", "));
        }
    }
    if let Ok(nuevas) = std::env::var("PONER_RAICES") {
        let mut bytes = nuevas.into_bytes();
        dar_la_vuelta(&mut bytes);
        println!("{}", STANDARD.encode(bytes));
    }
}
