//! La Biblioteca por obra con datos fijos: una serie a la que le faltan capítulos, dos que se llaman igual, una
//! película con dos copias y el cuadro de corregir.

use std::sync::Arc;

use undaload_engines::store::{Apuntada, Elemento, Visto};
use undaload_sources::entera::Episodio;
use undaload_sources::fichas::detalle::{Candidata, Dato, Detalle, Fuente, Quien};
use undaload_sources::fichas::{Serie, TemporadaPublica};

use super::biblioteca::{elemento, poner};
use crate::biblioteca::acciones::Cuadro;
use crate::biblioteca::obras::Averiguada;
use crate::biblioteca::semana::{PorSalir, Semana};
use crate::biblioteca::{self, Sitio, corregir};
use crate::state::{Dialogo, State};

const SERIE: &str = "serie:caminandes";

fn fuente(nombre: &str) -> Fuente {
    let que = match nombre {
        "Wikipedia" => vec![Dato::DeQueVa],
        "TVmaze" => vec![Dato::Fecha, Dato::Nota, Dato::Episodios],
        _ => vec![Dato::Genero, Dato::Direccion, Dato::Reparto],
    };
    Fuente {
        cuando: crate::consultor::ahora() - 3 * 24 * 60 * 60,
        ..Fuente::nueva(nombre, "https://ejemplo.org/".into(), que)
    }
}

fn temporada(numero: u32, cuantos: u32, año: u32) -> TemporadaPublica {
    TemporadaPublica {
        numero,
        episodios: (1..=cuantos)
            .map(|n| Episodio {
                numero: n,
                fecha: format!("{año}-{:02}-{:02}", 1 + n / 3, 1 + (n * 7) % 27),
                titulo: String::new(),
            })
            .collect(),
    }
}

fn de_la_serie() -> Detalle {
    let mut ultima = temporada(3, 6, 2026);
    // El último aún no se ha emitido.
    ultima.episodios[5].fecha = "2099-01-15".into();
    Detalle {
        id: "tvmaze:1".into(),
        nombre: "Caminandes".into(),
        año: Some(2013),
        que_es: "Serie de animación".into(),
        sinopsis: "Koro es una llama que vive en la Patagonia y siempre quiere lo que hay al otro lado: de la \
                   carretera, de la valla, del hielo. Cada capítulo es un corto sin palabras hecho con programas \
                   libres, y todo lo que se usó para hacerlo se puede descargar."
            .into(),
        generos: vec!["Animación".into(), "Comedia".into(), "Aventuras".into()],
        reparto: ["Koro", "Oti", "El guarda"]
            .map(|n| Quien {
                nombre: n.into(),
                papel: None,
            })
            .into(),
        nota: Some(8.1),
        minutos: Some(3),
        serie: Some(Serie {
            nombre: "Caminandes".into(),
            url: String::new(),
            estreno: Some(2013),
            sigue: true,
            clase: "Serie de animación".into(),
            temporadas: vec![temporada(1, 8, 2013), temporada(2, 10, 2016), ultima],
            corrida: false,
            cuenta: String::new(),
            generos: Vec::new(),
            nota: None,
            minutos: None,
        }),
        fuentes: vec![fuente("Wikipedia"), fuente("TVmaze"), fuente("Wikidata")],
        ..Detalle::default()
    }
}

fn con_la_serie(s: &mut State, averiguada: Option<Averiguada>) {
    super::equipo(s);
    let titulos = [
        "Llama Drama",
        "Gran Dillama",
        "Llamigos",
        "La valla",
        "El río",
        "Nieve",
        "De noche",
        "Vuelta",
    ];
    let primera = (1..=8_u32).map(|n| {
        let t = titulos[n as usize - 1];
        format!("Series/Caminandes/Temporada 1/Caminandes - 1x{n:02} - {t}.mkv")
    });
    let segunda = [1, 2, 3, 6, 7, 10_u32]
        .map(|n| format!("Series/Caminandes/Temporada 2/Caminandes.S02E{n:02}.1080p.WEB-DL.mkv"));
    let tercera = [1, 2_u32].map(|n| format!("Series/Caminandes/T3/{n:02}.mkv"));
    let otra = ["Series/Caminandes/Temporada 1/caminandes 1x02 castellano.avi".to_owned()];
    let elementos = primera
        .chain(segunda)
        .chain(tercera)
        .chain(otra)
        .zip(1..)
        .map(|(r, id)| Elemento {
            bajado: true,
            acceso: 1,
            ..elemento(id, &r, 180_000_000 + 9_000_000 * id.unsigned_abs())
        })
        .collect();
    if let Some(a) = averiguada {
        Arc::make_mut(&mut s.biblioteca.saber)
            .averiguadas
            .insert(SERIE.into(), a);
    }
    poner(s, elementos);
    let vistas: Vec<(String, Visto)> = s
        .biblioteca
        .fichas
        .iter()
        .filter(|f| f.parte.is_some_and(|p| p.temporada == Some(1)))
        .map(|f| {
            let id = format!("{}{}", crate::reproduccion::SUYO, f.e.ruta.display());
            let visto = Visto {
                visto: true,
                ..Visto::default()
            };
            (crate::continuar::clave_de_visto(&id, &f.e.ruta), visto)
        })
        .collect();
    s.vistos.poner_de_muestra(vistas);
}

pub(super) fn serie(s: &mut State) {
    con_la_serie(s, Some(Averiguada::Una(Arc::new(de_la_serie()))));
    biblioteca::entrar(s, &format!("g:{SERIE}"));
}

/// Sin preguntar a nadie: solo lo que dicen sus archivos.
pub(super) fn serie_sin_ficha(s: &mut State) {
    con_la_serie(s, None);
    biblioteca::entrar(s, &format!("g:{SERIE}"));
}

/// El día de dentro de tantos, como lo escriben las fichas.
fn dentro_de(dias: i64) -> String {
    crate::formato::dia_y_hora(crate::consultor::ahora() + dias * 86_400).0
}

/// Lo que se sigue: una que sale hoy, otra mañana, otra esta semana y una de la que faltan capítulos.
pub(super) fn siguiendo(s: &mut State) {
    con_la_serie(s, Some(Averiguada::Una(Arc::new(de_la_serie()))));
    let nombres = [
        "Caminandes",
        "Pioneer One",
        "L5",
        "La costa de los faros que nadie enciende",
        "Sanctuary",
    ];
    s.preferencias.series = nombres.map(str::to_owned).into();
    s.preferencias.personas.truncate(1);
    {
        let mut registro = crate::seguidos::abrir(&s.entorno.seguidos);
        for (nombre, dias, numero) in [
            ("Pioneer One", 1, 4),
            ("L5", 0, 2),
            ("La costa de los faros que nadie enciende", 4, 11),
            ("Sanctuary", 30, 1),
        ] {
            let serie = Serie {
                nombre: nombre.into(),
                url: String::new(),
                estreno: Some(2026),
                sigue: true,
                clase: "Serie".into(),
                temporadas: vec![TemporadaPublica {
                    numero: 2,
                    episodios: vec![Episodio {
                        numero,
                        fecha: dentro_de(dias),
                        titulo: String::new(),
                    }],
                }],
                corrida: false,
                cuenta: String::new(),
                generos: Vec::new(),
                nota: None,
                minutos: None,
            };
            registro.publicas.poner(nombre, serie);
        }
    }
    s.motivos_seguido.clear();
    s.pantalla = crate::state::Pantalla::Descargas;
}

/// Lo mismo, con lo que falta buscándose.
pub(super) fn siguiendo_buscando(s: &mut State) {
    siguiendo(s);
    s.faltan.poner_buscando("Caminandes");
}

/// Una serie que se sigue, con el porqué de las copias que no se eligieron de un capítulo que falta.
pub(super) fn serie_con_porques(s: &mut State) {
    use crate::eleccion::Porque;
    use crate::seguidos::NoElegida;
    serie(s);
    s.preferencias.series = vec!["Caminandes".into()];
    let falta = crate::biblioteca::obras::temporadas(&s.biblioteca, SERIE, "2026-12-01")
        .into_iter()
        .find_map(|t| Some((t.numero?, *t.faltan().first()?)));
    let Some((temporada, episodio)) = falta else {
        return;
    };
    let una = |titulo: &str, fuente: &str, tamano, porque| NoElegida {
        titulo: titulo.into(),
        fuente: fuente.into(),
        tamano,
        porque,
    };
    let suyas = vec![
        una(
            &format!("Caminandes.S{temporada:02}E{episodio:02}.1080p.WEB-DL.English.x264-BLENDER"),
            undaload_sources::SourceKind::DE_MUESTRA_CON_SERIES.nombre(),
            Some(1_420_000_000),
            Porque::OtroIdioma,
        ),
        una(
            &format!("Caminandes {temporada}x{episodio:02} [HDTV 720p][Castellano]"),
            undaload_sources::SourceKind::DE_MUESTRA.nombre(),
            Some(640_000_000),
            Porque::SinNadie,
        ),
        una(
            &format!("Caminandes S{temporada:02}E{episodio:02} 2160p REMUX Castellano"),
            undaload_sources::SourceKind::DE_MUESTRA_CON_ANIME.nombre(),
            Some(48_000_000_000),
            Porque::NoCabe,
        ),
    ];
    let clave = format!("caminandes s{temporada:02}e{episodio:02}");
    crate::seguidos::abrir(&s.entorno.seguidos)
        .episodio(&clave, 0)
        .no_elegidas = suyas;
    s.porques.insert(format!("{SERIE}-{temporada}-{episodio}"));
}

fn dos() -> Vec<Candidata> {
    [
        ("serie de 2013 · Blender", 2013),
        ("serie de 1998 · Canal Patagonia", 1998),
    ]
    .into_iter()
    .zip(1..)
    .map(|((dato, año), n)| Candidata {
        id: format!("tvmaze:{n}"),
        nombre: "Caminandes".into(),
        dato: dato.into(),
        año: Some(año),
    })
    .collect()
}

/// «La semana» con lo que viene de las series que se tienen.
pub(super) fn lo_que_viene(s: &mut State) {
    con_la_serie(s, Some(Averiguada::Una(Arc::new(de_la_serie()))));
    s.preferencias.semana = true;
    biblioteca::ir(s, Sitio::Semana);
    let salen = [
        ("Caminandes", 3, 6, "2026-12-26"),
        ("Silo", 4, 1, "2027-01-08"),
    ];
    s.biblioteca.semana = Some(Semana {
        por_salir: salen
            .map(|(serie, temporada, episodio, dia)| PorSalir {
                serie: serie.into(),
                clave: SERIE.into(),
                temporada,
                episodio,
                dia: dia.into(),
            })
            .into(),
        ..Semana::default()
    });
    s.biblioteca.semana_al_dia = true;
}

pub(super) fn serie_dudosa(s: &mut State) {
    con_la_serie(s, Some(Averiguada::Varias(dos())));
    biblioteca::entrar(s, &format!("g:{SERIE}"));
}

pub(super) fn corregir_una(s: &mut State) {
    serie(s);
    corregir::proponer(s, &[9]);
    s.biblioteca.averiguando.candidatas = Some((("Caminandes".into(), true), Ok(dos())));
}

pub(super) fn corregir_sin_nadie(s: &mut State) {
    serie(s);
    let ids: Vec<i64> = (1..=17).collect();
    corregir::proponer(s, &ids);
    s.biblioteca.averiguando.candidatas = Some((
        ("Caminandes".into(), true),
        Err("las fichas públicas no contestan".into()),
    ));
}

/// Lo que se pidió en privado: su título no sale solo por abrir el cuadro.
pub(super) fn corregir_privada(s: &mut State) {
    serie(s);
    s.biblioteca.retocar(&[9], |e| e.privado = true);
    corregir::proponer(s, &[9]);
}

/// Un libro que su archivo dice mal, con lo que ha salido al buscarlo.
pub(super) fn corregir_libro(s: &mut State) {
    use undaload_sources::fichas::ediciones::Edicion;
    super::biblioteca::rejilla(s);
    let libro = |f: &&std::sync::Arc<biblioteca::Ficha>| f.e.ruta.ends_with("La Regenta.epub");
    let Some(id) = s.biblioteca.fichas.iter().find(libro).map(|f| f.e.id) else {
        return;
    };
    biblioteca::suyos::proponer(s, &[id]);
    let suya = |titulo: &str, autor: &str, año| Edicion {
        titulo: titulo.into(),
        autor: autor.into(),
        año: Some(año),
    };
    if let Some(Dialogo::Biblioteca(Cuadro::Suyo(c))) = &mut s.dialogo {
        c.buscado = Some("La Regenta".into());
        c.hallados = Some(Ok(vec![
            suya("La Regenta", "Leopoldo Alas", 1884),
            suya(
                "La Regenta, edición anotada",
                "Leopoldo Alas, Gonzalo Sobejano",
                1981,
            ),
        ]));
    }
}

/// Lo que ya tenía la persona: se le ofrece buscar sus fichas, una vez.
pub(super) fn oferta(s: &mut State) {
    super::biblioteca::rejilla(s);
    s.biblioteca.mias = 124;
}

/// «¿Qué veo hoy?» con algo a medias, una película de un género que gustó y otra sin más.
pub(super) fn que_veo(s: &mut State) {
    use crate::continuar::{Como, Que, Sitio, Tarjeta};
    super::equipo(s);
    let peliculas = [
        ("cine:metropolis:1927", "Metropolis", "Ciencia ficción", 153),
        (
            "cine:viaje a la luna:1902",
            "Viaje a la Luna",
            "Ciencia ficción",
            13,
        ),
        ("cine:nosferatu:1922", "Nosferatu", "Terror", 94),
        (
            "cine:el maquinista de la general:1926",
            "El maquinista de La General",
            "Comedia",
            79,
        ),
    ];
    let saber = Arc::make_mut(&mut s.biblioteca.saber);
    for (clave, nombre, genero, minutos) in peliculas {
        let d = Detalle {
            // Con el mismo, serían copias de una sola.
            id: format!("wd:{clave}"),
            nombre: nombre.into(),
            generos: vec![genero.into()],
            minutos: Some(minutos),
            ..Detalle::default()
        };
        let suya = Averiguada::Una(Arc::new(d));
        saber.averiguadas.insert(clave.into(), suya);
    }
    saber.apuntadas.insert(
        peliculas[0].0.into(),
        Apuntada {
            clave: peliculas[0].0.into(),
            estrellas: Some(5),
            ..Apuntada::default()
        },
    );
    let rutas = [
        "Películas/Metropolis (1927).mkv",
        "Películas/Viaje a la Luna (1902).mkv",
        "Películas/Nosferatu (1922).mkv",
        "Películas/El maquinista de La General (1926).mkv",
    ];
    let elementos = rutas.iter().zip(1..).map(|(ruta, id)| Elemento {
        bajado: true,
        acceso: 1,
        ..elemento(id, ruta, 2_100_000_000)
    });
    poner(s, elementos.collect());
    // La que gustó ya se ha visto.
    let vista = s.biblioteca.ficha(1).map(|f| {
        let id = format!("{}{}", crate::reproduccion::SUYO, f.e.ruta.display());
        crate::continuar::clave_de_visto(&id, &f.e.ruta)
    });
    let visto = Visto {
        visto: true,
        ..Visto::default()
    };
    s.vistos.poner_de_muestra(vista.map(|clave| (clave, visto)));
    s.continuar.tarjetas = vec![Tarjeta {
        obra: "caminandes".into(),
        titulo: "Caminandes".into(),
        capitulo: Some("T2 · E3".into()),
        que: Que::AMedias {
            segundo: 1_260.0,
            duracion: Some(2_640.0),
        },
        como: Como::Lista,
        sitio: Some(Sitio {
            id: "c3".into(),
            indice: 0,
            ruta: "Caminandes/Caminandes.S02E03.mkv".into(),
        }),
        de_audio: false,
        adulta: false,
        imagen: String::new(),
    }];
    crate::hoy::abrir(s);
}

/// Con poco rato, nada cabe.
pub(super) fn que_veo_nada(s: &mut State) {
    que_veo(s);
    s.continuar.tarjetas.clear();
    Arc::make_mut(&mut s.biblioteca.saber).averiguadas.clear();
    crate::hoy::con_rato(s, crate::hoy::Rato::Media);
}

/// Una película con dos copias: una casilla, su ficha y sus estrellas.
pub(super) fn pelicula(s: &mut State) {
    super::equipo(s);
    let clave = "cine:metropolis:1927";
    let d = Detalle {
        id: "wd:Q1".into(),
        nombre: "Metrópolis".into(),
        año: Some(1927),
        que_es: "Película de 1927 dirigida por Fritz Lang".into(),
        sinopsis: "En una ciudad del futuro, unos pocos viven arriba y los que mueven las máquinas, bajo tierra. El \
                   hijo de quien manda baja, y ya no puede volver a mirar igual."
            .into(),
        generos: vec!["Ciencia ficción".into(), "Drama".into()],
        direccion: vec!["Fritz Lang".into()],
        reparto: ["Brigitte Helm", "Alfred Abel", "Gustav Fröhlich"]
            .map(|n| Quien {
                nombre: n.into(),
                papel: None,
            })
            .into(),
        minutos: Some(153),
        fuentes: vec![fuente("Wikipedia"), fuente("Wikidata")],
        ..Detalle::default()
    };
    Arc::make_mut(&mut s.biblioteca.saber)
        .averiguadas
        .insert(clave.into(), Averiguada::Una(Arc::new(d)));
    Arc::make_mut(&mut s.biblioteca.saber).apuntadas.insert(
        clave.into(),
        Apuntada {
            clave: clave.into(),
            estrellas: Some(4),
            ..Apuntada::default()
        },
    );
    poner(
        s,
        vec![
            elemento(
                1,
                "Películas/Metropolis.1927.2160p.BluRay.mkv",
                8_400_000_000,
            ),
            elemento(2, "Películas/metropolis.avi", 700_000_000),
            elemento(3, "Películas/Nosferatu.1922.1080p.mkv", 3_200_000_000),
            elemento(4, "Películas/Nosferatu (2024).mkv", 5_200_000_000),
            elemento(5, "Vídeos/Boda de Ana 2019.mp4", 900_000_000),
        ],
    );
    let abierta = s.biblioteca.entradas.iter().find(|e| e.ids.contains(&1));
    s.biblioteca.abierta = abierta.map(|e| e.clave.clone());
}
