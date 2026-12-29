//! Escenas de la obra entera: en la respuesta del asistente y en Buscar, llegando, con huecos, con mil resultados
//! y cuando no existe. Los títulos imitan los que dan las fuentes.

use std::sync::Arc;

use undaload_engines::EngineKind;
use undaload_sources::entera::{Clase, Episodio};
use undaload_sources::fichas::{Ficha, Lectura, Obra, Quien, Serie, TemporadaPublica, Tipo};
use undaload_sources::{Category, SourceKind};

use super::{asistente_vacio, equipo, resultado};
use crate::consultor::{FUENTES, Filtros};
use crate::entera;
use crate::entera::argumento::{Argumento, Contado};
use crate::modelo::Modelo;
use crate::state::{Busqueda, Mensaje, Respuesta, Resultado, Rol, State};

type Hoja = (&'static str, SourceKind, Category, f64, u64);

const K: SourceKind = SourceKind::DE_MUESTRA;
const N: SourceKind = SourceKind::DE_MUESTRA_CON_ANIME;
const EN_LA_TELE: SourceKind = SourceKind::PeerTube;
const EN_VIDEO: SourceKind = SourceKind::PeerTube;
const A: Category = Category::Anime;
const T: Category = Category::Tv;

fn copia((titulo, fuente, clase, gigas, gente): Hoja) -> Resultado {
    let mut r = resultado(titulo, fuente, clase, 0, gente);
    r.hit.size = Some((gigas * 1e9) as u64);
    // De después de todos los estrenos: un paquete puede traer la temporada entera.
    r.hit.added = Some(1_798_000_000);
    if fuente.es_plataforma() {
        r.hit.infohash = None;
        r.hit.seeders = None;
        r.hit.source_url = Some(format!("https://ejemplo.org/{}", titulo.len()));
        r.hit.video = Some(undaload_sources::hit::Video {
            autor: Some("Radio de ejemplo".to_owned()),
            segundos: Some(3_120),
            palabras_clave: Vec::new(),
        });
    } else {
        r.hit.magnet = r
            .hit
            .infohash
            .map(|h| format!("magnet:?xt=urn:btih:{}", h.to_hex()));
    }
    r
}

/// Tres temporadas y la cuarta anunciada.
fn de_puño() -> Ficha {
    let temporada = |numero: u32, cuantos: u32, año: u32| TemporadaPublica {
        numero,
        episodios: (1..=cuantos)
            .map(|n| Episodio {
                numero: n,
                fecha: format!("{año}-10-{:02}", n * 2),
                titulo: String::new(),
            })
            .collect(),
    };
    let titular = |t: &mut TemporadaPublica, titulos: [&str; 12]| {
        for (e, titulo) in t.episodios.iter_mut().zip(titulos) {
            e.titulo = titulo.to_owned();
        }
    };
    let mut primera = temporada(1, 12, 2015);
    let titulos = [
        "El más fuerte",
        "El cíborg solitario",
        "El científico obsesionado",
        "El ninja moderno",
        "El maestro definitivo",
        "La ciudad temible",
        "El mejor discípulo",
        "El rey del mar profundo",
        "Justicia inquebrantable",
        "Un peligro sin precedentes",
        "El dominador del universo",
        "El héroe más fuerte",
    ];
    titular(&mut primera, titulos);
    let mut segunda = temporada(2, 12, 2019);
    let titulos = [
        "El regreso del héroe",
        "El monstruo humano",
        "La caza de los héroes",
        "Un bólido de metal",
        "El torneo de artes marciales",
        "El levantamiento de los monstruos",
        "Los héroes de clase S",
        "La resistencia de los fuertes",
        "Un calvo y problemas de los que no se resuelven con un puñetazo ni con dos",
        "Rodeados de justicia",
        "Los gustos de cada cual",
        "Limpiar el destrozo del discípulo",
    ];
    titular(&mut segunda, titulos);
    let mut tercera = temporada(3, 12, 2025);
    tercera.episodios.push(Episodio {
        numero: 13,
        fecha: "2099-01-09".to_owned(),
        titulo: String::new(),
    });
    Ficha {
        nombre: "One-Punch Man".to_owned(),
        nombres: vec!["One Punch Man".to_owned(), "ワンパンマン".to_owned()],
        serie: Some(Serie {
            nombre: "One-Punch Man".to_owned(),
            url: "https://www.tvmaze.com/shows/4201/one-punch-man".to_owned(),
            estreno: Some(2015),
            sigue: true,
            corrida: false,
            cuenta: String::new(),
            generos: ["Acción", "Comedia", "Anime"].map(str::to_owned).into(),
            nota: Some(85),
            minutos: Some(24),
            clase: "Serie de animación".to_owned(),
            temporadas: vec![primera, segunda, tercera],
        }),
        lecturas: vec![Lectura {
            id: "Q1".to_owned(),
            tipo: Tipo::Serie,
            nombre: "One-Punch Man".to_owned(),
            dato: "serie de anime".to_owned(),
            tambien: None,
        }],
        ..Ficha::default()
    }
}

fn de_puño_copias() -> Vec<Resultado> {
    let mut hojas: Vec<Hoja> = vec![
        (
            "One Punch Man Temporada 1 Completa [BDRip 1080p][Castellano-Japonés]",
            K,
            A,
            12.4,
            64,
        ),
        (
            "[sam] One Punch Man Season 1 (BD 1080p HEVC FLAC) [Dual-Audio]",
            N,
            A,
            24.1,
            210,
        ),
        ("One Punch Man S01 1080p BluRay Latino", K, A, 9.8, 38),
        (
            "[sam] One Punch Man Season 2 (S02) (BD 1080p HEVC FLAC) [Dual-Audio]",
            N,
            A,
            21.6,
            180,
        ),
        (
            "[Ejemplo] One-Punch Man S3 (01-12) (1080p) [Batch]",
            N,
            A,
            16.9,
            540,
        ),
        ("One Punch Man OVA 01-06 [BD 1080p]", N, A, 4.1, 22),
        ("One Punch Man Road to Hero OVA [720p]", N, A, 0.4, 9),
        (
            "One-Punch Man v01-31 (2015-2025) (Digital)",
            K,
            Category::Libros,
            14.2,
            88,
        ),
        (
            "One Punch Man Tomo 01-20 [Castellano][Manga][CBR]",
            K,
            Category::Libros,
            3.1,
            12,
        ),
        (
            "One Punch Man Original Soundtrack [FLAC]",
            K,
            Category::Music,
            0.9,
            31,
        ),
        (
            "ONE PUNCH MAN A HERO NOBODY KNOWS-CODEX",
            K,
            Category::Games,
            9.7,
            45,
        ),
        (
            "Reboot - Episodio I - Star Wars y One Punch Man",
            EN_LA_TELE,
            Category::Otros,
            0.1,
            0,
        ),
        (
            "Top 10 peleas de One Punch Man",
            EN_VIDEO,
            Category::Otros,
            0.2,
            0,
        ),
    ];
    for titulo in [
        "One Punch Man 2x01 [HDTV 720p][Castellano]",
        "One Punch Man 2x02 [HDTV 720p][Castellano]",
        "One Punch Man 2x03 [HDTV 720p][Castellano]",
        "One Punch Man 2x04 [HDTV 720p][Castellano]",
        "One Punch Man 2x05 [HDTV 720p][Castellano]",
        "One Punch Man 2x08 [HDTV 720p][Castellano]",
        "One Punch Man 2x09 [HDTV 720p][Castellano]",
    ] {
        hojas.push((titulo, K, A, 0.6, 7));
    }
    hojas.into_iter().map(copia).collect()
}

/// Lo que se busca, ya contestado o a medias.
fn buscar(
    s: &mut State,
    (escrito, texto): (&str, &str),
    categoria: Option<Category>,
    copias: Vec<Resultado>,
    ficha: Option<Ficha>,
    faltan: usize,
) {
    equipo(s);
    s.preferencias.por_obra = true;
    s.categoria = categoria;
    s.consulta = rune::TextEdit::new(escrito);
    let idioma = entera::sin_idioma(escrito).map(|(_, i)| i.to_owned());
    let mut fuentes: Vec<_> = FUENTES.iter().map(|k| (*k, Respuesta::Lista(3))).collect();
    for f in fuentes.iter_mut().take(faltan) {
        f.1 = Respuesta::Esperando;
    }
    s.busqueda = Some(Busqueda {
        id: 1,
        texto: texto.to_owned(),
        lenguas: entera::lenguas_pedidas(escrito, idioma.as_deref()),
        filtros: Filtros {
            idioma,
            ..Filtros::default()
        },
        nombres: ficha.iter().flat_map(|f| f.nombres.clone()).collect(),
        fichando: ficha.is_none() && faltan > 0,
        ficha: ficha.map(Arc::new),
        fuentes,
        brutos: copias,
        categoria,
        asentada: faltan == 0,
        ..Busqueda::default()
    });
    s.reordenar();
}

/// Pedida para descargarla: ya va, se dice cuál y se puede deshacer.
pub fn descargada(s: &mut State) {
    serie(s);
    let Some(m) = s.mensajes.last_mut() else {
        return;
    };
    let claves = m.resultados.iter().map(|r| r.clave()).collect();
    m.para_bajar = Some(crate::hallado::ParaBajar::Bajadas(claves));
    m.texto = "Descargo «One Punch Man · T1 · 1080p · Castellano». He encontrado las 3 temporadas de «One Punch Man». \
               De la temporada 2 faltan los episodios 6, 7 y 10 a 12."
        .to_owned();
}

/// Lo que hace la app sin preguntar, lo que pregunta una vez, y las dos que pueden ser la que se señala.
pub(super) fn de_un_vistazo(s: &mut State) {
    use crate::hallado::{AMedias, ParaBajar};
    asistente_vacio(s);
    s.modelo = Modelo::Listo;
    let peli = |titulo: &str, gb: u64, gente: u64| {
        resultado(
            titulo,
            SourceKind::OTRA_DE_MUESTRA,
            Category::Movies,
            gb,
            gente,
        )
    };
    let dice = |texto: &str| Mensaje::nuevo(Rol::Asistente, texto);
    s.mensajes = vec![
        Mensaje::nuevo(Rol::Usuario, "¿la primera está en español?"),
        dice("«Nosferatu (1922)» no dice en qué idioma está."),
        Mensaje::nuevo(Rol::Usuario, "descarga la de 1080p"),
        Mensaje {
            resultados: vec![
                peli("Nosferatu 1922 1080p BluRay x265", 4, 60),
                peli("Nosferatu 1979 1080p BluRay x265", 6, 35),
            ],
            ..dice("Hay más de una que encaja, y no son la misma. Elige la que quieras.")
        },
        Mensaje::nuevo(Rol::Usuario, "borra Charade"),
        Mensaje {
            para_bajar: Some(ParaBajar::Borradas(AMedias::default(), true)),
            ..dice("«Charade (1963)» está en la Papelera.")
        },
        Mensaje::nuevo(Rol::Usuario, "bórralo todo"),
        Mensaje {
            para_bajar: Some(ParaBajar::PideBorrar(vec!["a".into(), "b".into()])),
            ..dice("Son 2 y ocupan 8,2 GB: «Dune (2021)», «Metropolis (1927)». ¿Las mando a la Papelera?")
        },
    ]
    .into();
}

/// La misma búsqueda, contada en la conversación.
fn en_el_asistente(s: &mut State, escrito: &str, dicho: &str) {
    let entorno = s.busqueda.take();
    asistente_vacio(s);
    s.modelo = Modelo::Listo;
    s.busqueda = entorno;
    s.mensajes = vec![
        Mensaje::nuevo(Rol::Usuario, escrito),
        Mensaje {
            busqueda: Some(1),
            ..Mensaje::nuevo(Rol::Asistente, dicho)
        },
    ]
    .into();
    s.reordenar();
}

const PUÑO: (&str, &str) = ("one punch español", "one punch");

/// «One punch español», como se pidió.
pub(super) fn serie(s: &mut State) {
    buscar(s, PUÑO, None, de_puño_copias(), Some(de_puño()), 0);
    en_el_asistente(s, PUÑO.0, "Busco «One Punch Man» en español.");
}

/// Un disco que se llama como un grupo y como el libro de otra: solo se cuenta el disco.
pub(super) fn mismo_nombre(s: &mut State) {
    let m = Category::Music;
    let copias = [
        (
            "Ana Rios - Marea Alta [1959, 2009 Faro 88697524922 REM] FLAC 88",
            K,
            m,
            0.313,
            97,
        ),
        ("Ana Rios - Marea alta (2009) [FLAC]", K, m, 0.32, 41),
        ("Ana Rios - Marea alta (2025) MP3 320", K, m, 0.08, 19),
        ("Marea alta [MP3 320]", K, m, 0.09, 6),
    ]
    .into_iter()
    .map(copia)
    .collect();
    let lecturas = [
        (Tipo::Disco, "álbum de Ana Rios"),
        (Tipo::Artista, "band that plays pop rock"),
        (
            Tipo::Libro,
            "Libro de Julia Faro (autora) publicado en 2024",
        ),
    ];
    let lecturas = lecturas.iter().zip(1..).map(|((tipo, dato), n)| Lectura {
        id: format!("Q{n}"),
        tipo: *tipo,
        nombre: "Marea alta".to_owned(),
        dato: (*dato).to_owned(),
        tambien: None,
    });
    let ficha = Ficha {
        nombre: "Marea alta".to_owned(),
        lecturas: lecturas.collect(),
        ..Ficha::default()
    };
    let escrito = "el disco marea alta, de ana rios. en flac si puede ser";
    buscar(s, (escrito, "Marea alta"), Some(m), copias, Some(ficha), 0);
    let plan = undaload_brain::assistant::SearchPlan {
        category: undaload_brain::assistant::Category::Music,
        ..undaload_brain::assistant::plan("Marea alta")
    };
    if let Some(b) = &mut s.busqueda {
        b.pedido = Some(Arc::new(crate::encontrar::pedido(&plan, escrito)));
    }
    en_el_asistente(s, escrito, "Busco «Marea alta» en FLAC.");
}

pub(super) fn serie_en_buscar(s: &mut State) {
    buscar(s, PUÑO, None, de_puño_copias(), Some(de_puño()), 0);
    contar(s);
}

/// Y ha llegado de qué va.
fn contar(s: &mut State) {
    let contado = Contado {
        texto: "Saitama entrenó tanto que vence a cualquiera de un puñetazo, y desde entonces se aburre. Mientras \
                busca un rival a su altura, se apunta a la Asociación de Héroes y acepta como alumno a Genos, un \
                cíborg que quiere ser tan fuerte como él."
            .to_owned(),
        url: "https://es.wikipedia.org/wiki/One-Punch_Man".to_owned(),
        en_ingles: false,
    };
    if let Some(b) = &mut s.busqueda {
        b.argumento = Argumento::Dicho(Arc::new(contado));
    }
    s.reordenar();
}

/// La segunda temporada, abierta: con qué se completa y en qué más idiomas está.
pub(super) fn temporada_abierta(s: &mut State) {
    serie_en_buscar(s);
    s.enteras.plegar_la_de_entrada(1);
    entera::alternar(s, 1, "Temporada(2)");
}

/// Una temporada de trescientos, de una serie acabada.
pub(super) fn larga(s: &mut State) {
    let mut ficha = de_puño();
    ficha.nombre = "La isla del faro".to_owned();
    ficha.nombres.clear();
    if let Some(serie) = &mut ficha.serie {
        serie.nombre = "La isla del faro".to_owned();
        serie.clase = "Serie de televisión".to_owned();
        serie.estreno = Some(2008);
        serie.sigue = false;
        serie.temporadas = vec![TemporadaPublica {
            numero: 1,
            episodios: (1..=300)
                .map(|n| Episodio {
                    numero: n,
                    fecha: format!("{}-{:02}-{:02}", 2008 + n / 60, 1 + n / 5 % 12, 1 + n % 28),
                    titulo: String::new(),
                })
                .collect(),
        }];
    }
    let titulos: Vec<String> = (1..=300)
        .map(|n| format!("La isla del faro S01E{n:03} 1080p Castellano"))
        .collect();
    let copias = titulos
        .iter()
        .map(|titulo| {
            let mut r = resultado(titulo, K, T, 1, 40);
            r.hit.magnet = r
                .hit
                .infohash
                .map(|h| format!("magnet:?xt=urn:btih:{}", h.to_hex()));
            r
        })
        .collect();
    let texto = "la isla del faro";
    buscar(s, (texto, texto), None, copias, Some(ficha), 0);
}

/// Por donde se empieza: abierta la primera.
pub(super) fn primera_abierta(s: &mut State) {
    serie_en_buscar(s);
    entera::alternar(s, 1, "Temporada(1)");
}

/// La misma, con la mitad ya en el Mac y uno descargándose.
pub(super) fn larga_empezada(s: &mut State) {
    s.transferencias = [("a1", "E001-E150", 100.0), ("a2", "E151", 40.0)]
        .map(|(id, cuales, progreso)| {
            let titulo = format!("La isla del faro S01{cuales} 1080p Castellano.mkv");
            super::recordar::bajada(id, EngineKind::Amule, &titulo, progreso)
        })
        .into();
    // Después: al abrir la temporada ya se mira lo que se tiene.
    larga(s);
}

/// Ya se tiene la primera, y la segunda está bajando.
pub(super) fn con_lo_mio(s: &mut State) {
    let una = |titulo: &str, id: &str, progreso| {
        super::recordar::bajada(id, EngineKind::Amule, titulo, progreso)
    };
    s.transferencias = vec![
        una("One Punch Man S01E01-E12 1080p.mkv", "a1", 100.0),
        una("One Punch Man 2x01 720p.mkv", "a2", 100.0),
        una("One Punch Man 2x02 720p.mkv", "a3", 38.0),
    ];
    serie_en_buscar(s);
}

/// Solo se sabe cómo se llama y cuántas temporadas hay; las copias van llegando.
pub(super) fn llegando(s: &mut State) {
    let copias = de_puño_copias().into_iter().take(4).collect();
    buscar(s, PUÑO, None, copias, Some(de_puño()), 21);
    en_el_asistente(s, PUÑO.0, "Busco «One Punch Man» en español.");
}

/// Aún no ha contestado nadie.
pub(super) fn esperando(s: &mut State) {
    buscar(s, PUÑO, None, Vec::new(), None, FUENTES.len());
}

/// Las fichas públicas no contestan y alguna fuente ha fallado: se dice lo encontrado y nada más.
pub(super) fn sin_ficha(s: &mut State) {
    buscar(s, PUÑO, None, de_puño_copias(), None, 0);
    if let Some(b) = &mut s.busqueda {
        for f in b.fuentes.iter_mut().step_by(5) {
            f.1 = Respuesta::Fallo("No se pudo conectar".into());
        }
    }
    s.reordenar();
}

/// Lo que no existe.
pub(super) fn no_existe(s: &mut State) {
    let escrito = "las crónicas de zarbulón";
    buscar(s, (escrito, escrito), None, Vec::new(), None, 0);
    en_el_asistente(s, escrito, "Busco «las crónicas de zarbulón».");
}

/// Mil resultados de una serie larga, con varios idiomas y calidades.
pub(super) fn mil(s: &mut State) {
    let mut ficha = de_puño();
    ficha.nombre = "La isla del faro".to_owned();
    ficha.nombres.clear();
    if let Some(serie) = &mut ficha.serie {
        serie.nombre = "La isla del faro".to_owned();
        serie.clase = "Serie de televisión".to_owned();
        serie.temporadas = (1..=8)
            .map(|numero| TemporadaPublica {
                numero,
                episodios: (1..=if numero == 5 { 60 } else { 13 })
                    .map(|n| Episodio {
                        numero: n,
                        fecha: format!("20{:02}-{:02}-{:02}", 14 + numero, 1 + n / 28, 1 + n % 28),
                        titulo: String::new(),
                    })
                    .collect(),
            })
            .collect();
    }
    let copias = (0..1_000_usize)
        .map(|i| {
            let (t, e) = (i % 8 + 1, i / 8 % 13 + 1);
            let como = [
                "1080p Castellano",
                "720p Latino",
                "2160p WEB-DL",
                "1080p Dual",
            ][i / 104 % 4];
            let titulo = match i % 41 {
                0 => format!("La isla del faro Temporada {t} Completa {como}"),
                1 => format!(
                    "La isla del faro ({}) Banda Sonora [FLAC] {i}",
                    2_000 + i % 20
                ),
                2 => format!("Curso de faros {i} con la isla del faro"),
                _ => format!("La isla del faro S{t:02}E{e:02} {como} {i}"),
            };
            let mut r = copia((
                "",
                K,
                if i % 41 == 1 { Category::Music } else { T },
                1.4,
                i as u64 % 90,
            ));
            let nueva = resultado(&titulo, K, r.hit.category, 1, i as u64 % 90);
            r.hit.title = titulo;
            r.hit.infohash = nueva.hit.infohash;
            r.hit.magnet = nueva
                .hit
                .infohash
                .map(|h| format!("magnet:?xt=urn:btih:{}", h.to_hex()));
            r.hit.idioma = nueva.hit.idioma;
            r.ficha = nueva.ficha;
            r
        })
        .collect();
    let texto = "la isla del faro";
    buscar(s, (texto, texto), None, copias, Some(ficha), 0);
}

fn obra(nombre: &str, año: u16, clase: Clase) -> Obra {
    Obra {
        id: format!("x:{nombre}"),
        nombre: nombre.to_owned(),
        llanos: vec![
            undaload_sources::publicacion::nombre_llano(nombre)
                .into_iter()
                .filter(|p| !matches!(p.as_str(), "the" | "of" | "a" | "and" | "de" | "la"))
                .collect(),
        ],
        año: Some(año),
        clase,
        fuera: None,
    }
}

/// Un grupo: discos por año, directos y recopilatorios.
pub(super) fn artista(s: &mut State) {
    let m = Category::Music;
    let copias = [
        ("Los Faroleros - Primera luz (1971) [FLAC]", K, m, 0.42, 61),
        ("Los Faroleros - Primera luz [MP3 320]", K, m, 0.11, 24),
        ("Los Faroleros - Marea alta (1973) [FLAC]", K, m, 0.39, 140),
        (
            "Los Faroleros - Animales de sal (1977) [FLAC]",
            K,
            m,
            0.44,
            52,
        ),
        (
            "Los Faroleros - El dique (1979) [FLAC 24bit]",
            K,
            m,
            1.9,
            90,
        ),
        (
            "Los Faroleros - Live at the Harbour (1980) [FLAC]",
            K,
            m,
            0.8,
            17,
        ),
        (
            "Los Faroleros - Discografía completa 1967-2014 [MP3 320]",
            K,
            m,
            6.4,
            210,
        ),
        (
            "Los Faroleros Tribute Band - Noche de faros",
            EN_VIDEO,
            m,
            0.2,
            0,
        ),
    ]
    .into_iter()
    .map(copia)
    .collect();
    let ficha = Ficha {
        nombre: "Los Faroleros".to_owned(),
        lecturas: vec![Lectura {
            id: "Q2".to_owned(),
            tipo: Tipo::Artista,
            nombre: "Los Faroleros".to_owned(),
            dato: "grupo de rock progresivo".to_owned(),
            tambien: None,
        }],
        obras: vec![
            obra("Primera luz", 1971, Clase::Discos),
            obra("Marea alta", 1973, Clase::Discos),
            obra("Animales de sal", 1977, Clase::Discos),
            obra("El dique", 1979, Clase::Discos),
        ],
        quien: Some(Quien {
            tipo: Tipo::Artista,
            nombre: "Los Faroleros".to_owned(),
            url: "https://musicbrainz.org/artist/0".to_owned(),
        }),
        ..Ficha::default()
    };
    buscar(
        s,
        ("los faroleros", "los faroleros"),
        Some(m),
        copias,
        Some(ficha),
        0,
    );
}

/// Una saga de cine de la que hay también libros y un juego, y otra obra con el mismo nombre.
pub(super) fn saga(s: &mut State) {
    let p = Category::Movies;
    let copias = [
        (
            "Metropolis (1927) Restored 1080p BluRay x265",
            K,
            p,
            6.0,
            412,
        ),
        ("Metropolis (1927) 2160p", K, p, 31.0, 96),
        ("Metropolis 1927 Castellano 720p", K, p, 2.1, 58),
        ("Metropolis (2001) 1080p BluRay Dual Audio", K, p, 7.7, 130),
        ("Metropolis (2001) Latino 720p", K, p, 1.6, 12),
        (
            "Metropolis Original Soundtrack (1927) [FLAC]",
            K,
            Category::Music,
            0.7,
            14,
        ),
        (
            "Thea von Harbou - Metropolis.epub",
            K,
            Category::Libros,
            0.002,
            33,
        ),
        (
            "Dream Theater - Metropolis Pt. 2",
            K,
            Category::Music,
            0.5,
            60,
        ),
    ]
    .into_iter()
    .map(copia)
    .collect();
    let ficha = Ficha {
        nombre: "Metrópolis".to_owned(),
        nombres: vec!["Metropolis".to_owned()],
        lecturas: vec![
            Lectura {
                id: "Q3".to_owned(),
                tipo: Tipo::Pelicula,
                nombre: "Metrópolis".to_owned(),
                dato: "película de 1927 dirigida por Fritz Lang".to_owned(),
                tambien: None,
            },
            Lectura {
                id: "Q4".to_owned(),
                tipo: Tipo::Pelicula,
                nombre: "Metrópolis".to_owned(),
                dato: "película de animación de 2001".to_owned(),
                tambien: None,
            },
            Lectura {
                id: "Q5".to_owned(),
                tipo: Tipo::Libro,
                nombre: "Metrópolis".to_owned(),
                dato: "novela de Thea von Harbou".to_owned(),
                tambien: None,
            },
        ],
        ..Ficha::default()
    };
    buscar(
        s,
        ("metrópolis", "metrópolis"),
        None,
        copias,
        Some(ficha),
        0,
    );
}

/// Quien dirige y sale en sus películas: cada una en su fila, con el nombre que tiene aquí.
pub(super) fn persona(s: &mut State) {
    let p = Category::Movies;
    let i = SourceKind::InternetArchive;
    let copias = [
        ("The General (1926) Buster Keaton", i, p, 1.2, 0),
        ("The General 1926 1080p BluRay", K, p, 8.4, 61),
        ("The.General.1926.720p.BluRay.x264", K, p, 4.4, 38),
        ("Sherlock Jr. (1924)", i, p, 0.7, 0),
        ("Sherlock Jr 1924 1080p BluRay", K, p, 4.9, 47),
        ("Cops (1922)", i, p, 0.3, 0),
        ("The Cameraman 1928 1080p", K, p, 7.1, 22),
        ("One Week (1920) Buster Keaton", i, p, 0.4, 0),
        ("Buster Keaton Collection 1917-1923 DVDRip", K, p, 9.8, 15),
    ]
    .into_iter()
    .map(copia)
    .collect();
    let suya = |nombre: &str, fuera: Option<&str>, año: u16| {
        let mut o = obra(nombre, año, Clase::Peliculas);
        if let Some(fuera) = fuera {
            let llano = undaload_sources::publicacion::nombre_llano(fuera);
            o.llanos
                .push(llano.into_iter().filter(|p| p != "the").collect());
            o.fuera = Some(fuera.to_owned());
        }
        o
    };
    let ficha = Ficha {
        nombre: "Buster Keaton".to_owned(),
        lecturas: vec![Lectura {
            id: "Q103949".to_owned(),
            tipo: Tipo::Cine,
            nombre: "Buster Keaton".to_owned(),
            dato: "actor y cómico estadounidense (1895–1966)".to_owned(),
            tambien: None,
        }],
        obras: vec![
            suya("El maquinista de La General", Some("The General"), 1926),
            suya("El moderno Sherlock Holmes", Some("Sherlock Jr."), 1924),
            suya("Cops", None, 1922),
            suya("El cameraman", Some("The Cameraman"), 1928),
            suya("Una semana", Some("One Week"), 1920),
        ],
        quien: Some(Quien {
            tipo: Tipo::Cine,
            nombre: "Buster Keaton".to_owned(),
            url: "https://www.wikidata.org/wiki/Q103949".to_owned(),
        }),
        ..Ficha::default()
    };
    buscar(
        s,
        ("películas de buster keaton", "películas de buster keaton"),
        None,
        copias,
        Some(ficha),
        0,
    );
}

/// Se llaman igual una novela, varias películas y una serie, y no se ha dicho cuál se quiere.
pub(super) fn tres(s: &mut State) {
    let (p, b) = (Category::Movies, Category::Libros);
    let copias = [
        ("Los miserables (1935) 720p", K, p, 0.9, 6),
        ("Los miserables (1958) 1080p BluRay", K, p, 8.1, 12),
        ("Los miserables (1925) DVDRip", K, p, 1.1, 4),
        ("Los miserables (1925) 1080p", K, p, 5.1, 9),
        ("Los miserables (1952) 720p", K, p, 2.2, 3),
        ("Los miserables S01 1080p WEB", K, T, 11.0, 40),
        ("Los miserables S01E01 720p", K, T, 0.9, 12),
        ("Los miserables S01E02 720p", K, T, 0.9, 11),
        ("Los miserables.epub", K, b, 0.002, 30),
        (
            "Los miserables — Victor Hugo",
            SourceKind::Gutenberg,
            b,
            0.003,
            0,
        ),
        ("Los miserables - Victor Hugo.pdf", K, b, 0.012, 8),
    ]
    .into_iter()
    .map(copia)
    .collect();
    let lectura = |id: &str, tipo, dato: &str| Lectura {
        id: id.to_owned(),
        tipo,
        nombre: "Los miserables".to_owned(),
        dato: dato.to_owned(),
        tambien: None,
    };
    let ficha = Ficha {
        nombre: "Los miserables".to_owned(),
        nombres: vec!["Les Misérables".to_owned()],
        lecturas: vec![
            lectura("Q180736", Tipo::Libro, "novela de Victor Hugo"),
            lectura("Q259574", Tipo::Pelicula, "película de 1935"),
            lectura("Q1", Tipo::Serie, "serie de televisión"),
        ],
        ..Ficha::default()
    };
    buscar(
        s,
        ("los miserables", "los miserables"),
        None,
        copias,
        Some(ficha),
        0,
    );
}

/// Un corto que cada cual escribe a su manera, con las pistas de su música sueltas, un trozo perdido y enlaces.
pub(super) fn corto(s: &mut State) {
    let (p, m, e) = (Category::Movies, Category::Music, SourceKind::Ed2k);
    let otros = Category::Otros;
    let pista =
        "[usenet sitio.org] El faro (2010) DMRip 1080p [Grupo] - El faro - Original film score";
    let pistas: Vec<(String, f64)> = [
        ("01 - La lámpara", 0.0041),
        ("02 - Niebla", 0.0037),
        ("04 - La travesía", 0.0037),
        ("07 - Me quedo aquí", 0.0068),
    ]
    .iter()
    .map(|(n, g)| (format!("{pista}/{n}.mp3"), *g))
    .collect();
    let mut copias: Vec<Resultado> = [
        ("El faro (2010) 1080p WEB H264 Dual Audio", K, p, 0.58, 91),
        ("El faro 2010 2160p UHD", K, p, 5.5, 2),
        ("El faro", K, p, 0.10, 5),
        ("El faro 2009 720p", K, p, 0.38, 1),
        ("El faro - Open Movie by Estudio Marea.mp4", e, p, 0.129, 1),
        (
            "El faro - Third Open Movie by Estudio Marea.mp4",
            e,
            p,
            0.13,
            1,
        ),
        ("[kad sitio.org] el-faro-2048-stereo.mp4", e, p, 0.0699, 1),
        (
            "estudio / 1907 / El faro",
            SourceKind::InternetArchive,
            p,
            0.337,
            0,
        ),
        ("El faro II (2015) 1080p", K, p, 1.4, 14),
        (
            "[usenet sitio.org] El.faro.2010.x264HD.part2.rar",
            e,
            otros,
            0.002,
            0,
        ),
        (
            "El faro (Short 2010) - ficha.url",
            e,
            otros,
            0.000_000_063,
            1,
        ),
        (
            "[kad sitio.org] el-faro-2048-stereo.gif",
            e,
            otros,
            0.000_322,
            1,
        ),
        (
            "Ana Rios - El faro y la niebla.epub",
            K,
            Category::Libros,
            0.021,
            6,
        ),
        ("Cómo se hizo El faro (making of)", K, p, 0.4, 3),
    ]
    .into_iter()
    .map(copia)
    .collect();
    for (titulo, gigas) in pistas {
        let mut r = resultado(&titulo, e, m, 0, 1);
        r.hit.size = Some((gigas * 1e9) as u64);
        copias.push(r);
    }
    let ficha = Ficha {
        nombre: "El faro".to_owned(),
        nombres: vec!["Proyecto Marea".to_owned()],
        lecturas: vec![Lectura {
            id: "Q6".to_owned(),
            tipo: Tipo::Pelicula,
            nombre: "El faro".to_owned(),
            dato: "2010 computer-generated short film".to_owned(),
            tambien: None,
        }],
        obras: vec![Obra {
            id: "wd:Q6".to_owned(),
            nombre: "El faro".to_owned(),
            llanos: vec![vec!["faro".to_owned()]],
            año: Some(2010),
            clase: Clase::Peliculas,
            fuera: None,
        }],
        ..Ficha::default()
    };
    buscar(s, ("el faro", "el faro"), None, copias, Some(ficha), 0);
}

/// El mismo, con una de sus copias en Descargas: a medias o ya entera.
fn corto_con(s: &mut State, progreso: f64) {
    corto(s);
    let obra = s.entera.clone().expect("hay obra");
    // No la que se propone: quien bajó otra copia tiene la obra igual.
    let otra = obra
        .copias
        .iter()
        .find(|r| r.hit.title.contains("2160p"))
        .expect("está la grande");
    let id = otra.hit.infohash.expect("tiene huella").to_hex();
    s.transferencias = vec![super::recordar::bajada(
        &id,
        EngineKind::Rqbit,
        "El faro 2010 2160p UHD.mkv",
        progreso,
    )];
    s.reordenar();
}

pub(super) fn corto_bajando(s: &mut State) {
    corto_con(s, 34.0);
}

pub(super) fn corto_mio(s: &mut State) {
    corto_con(s, 100.0);
}

/// Una canción con quien la toca, entre lo que solo comparte una palabra.
pub(super) fn cancion(s: &mut State) {
    let m = Category::Music;
    let copias = [
        (
            "musica-Ana-Rios-Canon-in-D-Major.mp3",
            SourceKind::Ed2k,
            m,
            0.0119,
            4,
        ),
        (
            "[torrent sitio.org] muestrario-clasico - Ana_Rios_-_Canon_in_D_Major.mp3",
            SourceKind::Ed2k,
            m,
            0.0119,
            1,
        ),
        ("Ana S01E01 The Breakup 1080p WEB", K, T, 1.5, 400),
        ("Ana Gates I m Him 2 2025 Mp3 320kbps", K, m, 0.08, 90),
        ("THE CANON OF BALLS v1.4.5", K, Category::Games, 0.9, 50),
        ("METAL SUITS Build 19339291", K, Category::Games, 1.1, 60),
        ("Pachelbel's Greatest Hit Canon In D", K, m, 0.022, 3),
    ]
    .into_iter()
    .map(copia)
    .collect();
    let escrito = "Ana Rios Canon in D";
    buscar(s, (escrito, escrito), None, copias, None, 0);
}

/// La misma búsqueda, en lista.
pub(super) fn cancion_en_lista(s: &mut State) {
    cancion(s);
    s.preferencias.por_obra = false;
}

/// Nada se llama como lo buscado: lo que ha llegado se enseña diciéndolo.
pub(super) fn nada_se_llama_asi(s: &mut State) {
    cancion(s);
    s.preferencias.por_obra = false;
    if let Some(b) = &mut s.busqueda {
        b.brutos.retain(|r| !r.hit.title.contains("Rios"));
    }
    s.reordenar();
}

/// Un modelo de IA: del tamaño más pequeño al mayor, con los que no caben al final de su fila.
pub(super) fn modelo(s: &mut State) {
    let m = Category::Modelos;
    let h = SourceKind::HuggingFace;
    let copias = [
        ("Faro3-0.6B-Q8_0.gguf", h, m, 0.6, 40),
        ("Faro3-8B-Q4_K_M.gguf", h, m, 5.0, 310),
        ("Faro3-8B-Q8_0.gguf", h, m, 8.7, 120),
        ("Faro3-30B-A3B-Q4_K_M.gguf", h, m, 18.6, 95),
        ("Faro3-235B-A22B-Q4_K_M.gguf", h, m, 142.0, 20),
    ]
    .into_iter()
    .map(copia)
    .collect();
    buscar(s, ("faro3", "faro3"), Some(m), copias, None, 0);
}
