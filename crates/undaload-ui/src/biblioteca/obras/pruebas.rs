use std::path::PathBuf;

use undaload_engines::store::Elemento;
use undaload_sources::fichas::{Serie, TemporadaPublica};

use super::*;
use crate::biblioteca::Lectura;

fn fichas(rutas: &[&str]) -> Vec<Ficha> {
    rutas
        .iter()
        .zip(1..)
        .map(|(r, id)| {
            let ruta = PathBuf::from("/yo").join(r);
            let l = Lectura::de(&ruta, false, &[PathBuf::from("/yo")]);
            let e = Elemento {
                id,
                ruta,
                tamano: 1_000 * id.unsigned_abs(),
                ..Elemento::default()
            };
            Ficha::nueva(e, l)
        })
        .collect()
}

fn obra_de(f: &Ficha) -> (&str, &str) {
    f.obra
        .as_ref()
        .map_or(("", ""), |o| (o.clave.as_str(), o.titulo.as_str()))
}

fn con_ficha(saber: &mut Saber, clave: &str, id: &str, nombre: &str) {
    let d = Detalle {
        id: id.into(),
        nombre: nombre.into(),
        ..Detalle::default()
    };
    saber
        .averiguadas
        .insert(clave.into(), Averiguada::Una(Arc::new(d)));
}

#[test]
fn cada_cosa_va_con_lo_suyo_y_lo_que_no_se_sabe_se_queda_suelto() {
    let mut f = fichas(&[
        "Series/Silo/Silo.S01E01.mkv",
        "Series/Silo/silo 1x02.avi",
        "Series/Silo/Season 2/03 - Solo.mkv",
        "Películas/Metropolis.1927.2160p.mkv",
        "Películas/metropolis.avi",
        "Películas/Dune.1984.1080p.mkv",
        "Películas/Dune (2021).mkv",
        "Películas/dune.avi",
        "Series/Doctor Who (2005)/Doctor.Who.2005.S04E09.mkv",
        "Series/Doctor Who (1963)/Doctor.Who.1963.S01E01.avi",
        "Vídeos/Boda de Ana 2019.mp4",
    ]);
    unir(&mut f, &Saber::default());
    assert!(f[..3].iter().all(|f| obra_de(f) == ("serie:silo", "Silo")));
    assert_eq!(f[2].l.titulo, "Silo · T2 · E3");
    // Solo hay una que se llame así: la que no dice el año es esa.
    assert_eq!(obra_de(&f[4]), obra_de(&f[3]));
    // De Dune hay dos: la que no lo dice no se le da a ninguna.
    assert_ne!(obra_de(&f[5]).0, obra_de(&f[6]).0);
    assert_eq!(obra_de(&f[7]).0, "cine:dune");
    assert_ne!(obra_de(&f[8]).0, obra_de(&f[9]).0, "no son la misma");
    assert_eq!(obra_de(&f[10]), ("", ""));
    assert_eq!(f[10].l.clase, Clase::Videos);
}

/// Lo de adultos y lo de la persona, nunca: su título no sale del Mac.
#[test]
fn solo_se_pregunta_por_lo_que_consta_que_es_una_obra() {
    let mut f = fichas(&[
        "Series/Silo/Silo.S01E01.mkv",
        "Vídeos/Boda de Ana 2019.mp4",
        "Adultos/Series/Algo.S01E01.mkv",
        "Libros/Niebla.epub",
    ]);
    unir(&mut f, &Saber::default());
    assert_eq!(
        f.iter().map(se_pregunta).collect::<Vec<_>>(),
        [true, false, false, false]
    );
}

#[test]
fn la_misma_ficha_es_la_misma_obra_y_lleva_su_nombre() {
    let mut f = fichas(&[
        "Series/La casa de papel/La.Casa.de.Papel.S01E01.mkv",
        "Series/La casa de papel/La casa de papel T1 E2.mkv",
        "Series/Money Heist/Money.Heist.S02E01.mkv",
    ]);
    let mut saber = Saber::default();
    con_ficha(
        &mut saber,
        "serie:la casa de papel",
        "tvmaze:1",
        "La casa de papel",
    );
    con_ficha(
        &mut saber,
        "serie:money heist",
        "tvmaze:1",
        "La casa de papel",
    );
    unir(&mut f, &saber);
    assert!(
        f.iter()
            .all(|f| obra_de(f) == ("serie:la casa de papel", "La casa de papel"))
    );
    assert_eq!(f[2].l.titulo, "La casa de papel · T2 · E1");
}

#[test]
fn lo_corregido_manda_lo_hereda_lo_que_llegue_y_uno_solo_no_toca_a_los_demas() {
    let rutas = [
        "Series/Slio/Slio.S01E01.mkv",
        "Series/Slio/Slio.S01E02.mkv",
        "Películas/Otra (2001).mkv",
    ];
    let mut f = fichas(&rutas);
    let mut saber = Saber::default();
    let mut decir = |clave: String, va_con: &str, titulo: &str| {
        let a = Apuntada {
            clave: clave.clone(),
            va_con: Some(va_con.into()),
            titulo: Some(titulo.into()),
            ..Apuntada::default()
        };
        saber.apuntadas.insert(clave, a);
    };
    decir("serie:slio".into(), "serie:silo", "Silo");
    decir(clave_de_archivo(&f[2]), "serie:silo#1x7", "Silo");
    unir(&mut f, &saber);
    assert!(
        f.iter().all(|f| obra_de(f) == ("serie:silo", "Silo")),
        "{f:?}"
    );
    assert_eq!(f[2].l.titulo, "Silo · T1 · E7");
    // Lo que llegue mañana con ese nombre.
    let mut nueva = fichas(&["Series/Slio/Slio.S01E03.mkv"]);
    unir(&mut nueva, &saber);
    assert_eq!(obra_de(&nueva[0]).0, "serie:silo");
    // «No es ninguna».
    let clave = clave_de_archivo(&f[0]);
    saber.apuntadas.insert(
        clave.clone(),
        Apuntada {
            clave,
            va_con: Some(String::new()),
            ..Apuntada::default()
        },
    );
    unir(&mut f, &saber);
    assert_eq!((obra_de(&f[0]).0, f[0].l.clase), ("", Clase::Videos));
    assert_eq!(obra_de(&f[1]).0, "serie:silo");
    // Y volver atrás la devuelve a su sitio.
    saber.apuntadas.clear();
    unir(&mut f, &saber);
    assert_eq!(obra_de(&f[0]).0, "serie:slio");
    assert_eq!(f[0].l.titulo, "Slio · T1 · E1");
}

fn publica(corrida: bool, temporadas: &[(u32, &[(u32, &str)])]) -> Serie {
    Serie {
        nombre: "Silo".into(),
        url: String::new(),
        estreno: Some(2023),
        sigue: true,
        clase: "Serie".into(),
        corrida,
        cuenta: String::new(),
        generos: Vec::new(),
        nota: None,
        minutos: None,
        temporadas: temporadas
            .iter()
            .map(|(numero, e)| TemporadaPublica {
                numero: *numero,
                episodios: e
                    .iter()
                    .map(|(n, f)| Episodio {
                        numero: *n,
                        fecha: (*f).into(),
                        titulo: String::new(),
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn biblioteca(rutas: &[&str], serie: Serie) -> Biblioteca {
    let mut b = Biblioteca::default();
    let d = Detalle {
        id: "tvmaze:7".into(),
        nombre: "Silo".into(),
        serie: Some(serie),
        ..Detalle::default()
    };
    Arc::make_mut(&mut b.saber)
        .averiguadas
        .insert("serie:silo".into(), Averiguada::Una(Arc::new(d)));
    let mut f = fichas(rutas);
    unir(&mut f, &b.saber);
    b.poner_fichas(Arc::new(f));
    b
}

const HOY: &str = "2026-12-23";

#[test]
fn falta_lo_emitido_que_no_se_tiene_y_nada_mas() {
    let b = biblioteca(
        &[
            "Series/Silo/Silo.S01E01.mkv",
            "Series/Silo/Silo.S01E03E04.mkv",
            "Series/Silo/silo 1x01.avi",
        ],
        publica(
            false,
            &[
                (
                    1,
                    &[
                        (1, "2023-05-05"),
                        (2, "2023-05-05"),
                        (3, "2023-05-12"),
                        (4, "2023-05-19"),
                        (5, ""),
                    ],
                ),
                (2, &[(1, "2024-11-15"), (2, "2027-01-08")]),
            ],
        ),
    );
    let t = temporadas(&b, "serie:silo", HOY);
    assert_eq!(t.len(), 2);
    assert_eq!(
        t[0].faltan(),
        [2],
        "el 4 va con el 3, y del 5 no se sabe el día"
    );
    assert_eq!(
        t[0].capitulos[0].ids,
        [3, 1],
        "sus dos copias, la mayor primero"
    );
    assert_eq!(t[1].faltan(), [1], "el 2 aún no se ha emitido");
    let d = b.saber.detalle("serie:silo").unwrap();
    assert_eq!(proximo(d, HOY), Some((2, 2, "2027-01-08".into())));
}

/// Numerada de otra manera, decir que falta lo que se tiene sería mentir.
#[test]
fn con_otra_numeracion_no_se_dice_que_falte_nada() {
    let publicos: &[(u32, &[(u32, &str)])] = &[(1, &[(1, "2023-05-05"), (2, "2023-05-05")])];
    let de_corrido = biblioteca(&["Anime/Silo/Silo - 01.mkv"], publica(false, publicos));
    assert!(
        temporadas(&de_corrido, "serie:silo", HOY)
            .iter()
            .all(|t| t.faltan().is_empty())
    );
    let de_mas = biblioteca(&["Series/Silo/Silo.S01E09.mkv"], publica(false, publicos));
    assert!(
        temporadas(&de_mas, "serie:silo", HOY)
            .iter()
            .all(|t| t.faltan().is_empty())
    );
    let corrida = biblioteca(&["Anime/Silo/Silo - 01.mkv"], publica(true, publicos));
    let t = temporadas(&corrida, "serie:silo", HOY);
    assert_eq!(
        (t.len(), t[0].faltan()),
        (1, vec![2]),
        "las dos cuentan igual"
    );
}

/// Lo que viene de las series que se tienen, en su día y sin repetir.
#[test]
fn la_semana_dice_lo_que_viene() {
    let mut s = crate::state::State::default();
    s.preferencias.semana = true;
    s.biblioteca = biblioteca(
        &["Series/Silo/Silo.S01E01.mkv", "Series/Silo/Silo.S01E02.mkv"],
        publica(
            false,
            &[(
                1,
                &[
                    (1, "2026-12-01"),
                    (2, "2026-12-08"),
                    (3, "2026-12-26"),
                    (4, "2027-03-01"),
                ],
            )],
        ),
    );
    // El 23 de diciembre de 2026.
    let ahora = 1_798_027_200;
    let semana = crate::biblioteca::semana::de(&s, ahora).expect("hay algo que decir");
    let dichos: Vec<_> = semana
        .por_salir
        .iter()
        .map(|p| (p.serie.as_str(), p.episodio, p.dia.as_str()))
        .collect();
    assert_eq!(dichos, [("Silo", 3, "2026-12-26")]);
}

/// Una biblioteca grande: juntarla se hace fuera de la ventana; volver a calcular qué se ve, dentro, y no puede
/// notarse.
#[test]
fn con_diez_mil_se_junta_y_se_busca_deprisa() {
    let rutas: Vec<String> = (0..10_000)
        .map(|i| match i % 4 {
            0 => format!(
                "Películas/Una película {i} (19{:02}).1080p.mkv",
                20 + i % 80
            ),
            _ => format!(
                "Series/Serie {}/Serie {}.S{:02}E{:02}.mkv",
                i % 300,
                i % 300,
                1 + i % 5,
                i % 20
            ),
        })
        .collect();
    let mut f = fichas(&rutas.iter().map(String::as_str).collect::<Vec<_>>());
    let reloj = std::time::Instant::now();
    unir(&mut f, &Saber::default());
    let unido = reloj.elapsed();
    let mut s = crate::state::State {
        pantalla: crate::state::Pantalla::Biblioteca,
        ..Default::default()
    };
    s.biblioteca.poner_fichas(Arc::new(f));
    let reloj = std::time::Instant::now();
    crate::biblioteca::poner_al_dia_ya(&mut s);
    let visto = reloj.elapsed();
    s.biblioteca.buscar = rune::TextEdit::new("de los 80 sin ver -serie");
    let reloj = std::time::Instant::now();
    s.biblioteca.sucia = true;
    crate::biblioteca::poner_al_dia_ya(&mut s);
    println!(
        "unir {unido:?}, ver {visto:?}, buscar {:?}",
        reloj.elapsed()
    );
    assert!(!s.biblioteca.entradas.is_empty());
    // Sin optimizar y con el Mac ocupado: solo caza que deje de ser proporcional.
    assert!(visto < std::time::Duration::from_secs(4), "{visto:?}");
}

/// Lo marcado cuando aún no se sabía que eran la misma sigue valiendo al juntarse.
#[test]
fn al_cambiar_de_nombre_no_se_pierde_lo_marcado() {
    let clave = "serie:money heist#2x1".to_owned();
    let mut b = Biblioteca::default();
    let saber = Arc::make_mut(&mut b.saber);
    saber.apuntadas.insert(
        clave.clone(),
        Apuntada {
            clave,
            estrellas: Some(4),
            ..Apuntada::default()
        },
    );
    con_ficha(
        saber,
        "serie:la casa de papel",
        "tvmaze:1",
        "La casa de papel",
    );
    con_ficha(saber, "serie:money heist", "tvmaze:1", "La casa de papel");
    let mut f = fichas(&[
        "Series/La casa de papel/La.Casa.de.Papel.S01E01.mkv",
        "Series/La casa de papel/La.Casa.de.Papel.S01E02.mkv",
        "Series/Money Heist/Money.Heist.S02E01.mkv",
    ]);
    unir(&mut f, &b.saber);
    assert_eq!(obra_de(&f[2]).0, "serie:la casa de papel");
    b.poner_fichas(Arc::new(f));
    let estrellas = |id| b.ficha(id).and_then(|f| b.marca(f)?.estrellas);
    assert_eq!((estrellas(1), estrellas(3)), (None, Some(4)));
}
