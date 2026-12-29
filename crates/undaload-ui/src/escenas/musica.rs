//! La música en sus tres tamaños, con y sin letra, y su biblioteca. Discos y autores del dominio público.

use std::path::PathBuf;
use std::sync::Arc;

use undaload_engines::musica::{Cancion, Etiquetas, Ganancia, Letra, Lista, Oida, Pieza, Reglas};
use undaload_engines::onda::Onda;
use undaload_engines::store::Elemento;
use undaload_reproductor::{Capitulo, Imagen, Pista, Tipo};

use crate::biblioteca::{Ficha, Lectura};
use crate::musica::cola::Tema;
use crate::musica::listas::{self, Abierta, Pestana};
use crate::musica::{self, DeDonde, Desplegado, Junta, Panel, Sitio, clave_de_caratula, etiquetar};
use crate::reproduccion::Viendo;
use crate::state::{Pantalla, State};

const DISCOS: [(&str, &str, &str, u16, usize); 9] = [
    ("Suite Bergamasque", "Claude Debussy", "Clásica", 1905, 4),
    ("Nocturnos", "Frédéric Chopin", "Clásica", 1833, 21),
    ("Gymnopédies", "Erik Satie", "Clásica", 1888, 3),
    ("Goyescas", "Enrique Granados", "Clásica", 1911, 7),
    ("Suite española", "Isaac Albéniz", "Clásica", 1886, 8),
    (
        "Maple Leaf Rag y otros",
        "Scott Joplin",
        "Ragtime",
        1899,
        12,
    ),
    ("St. Louis Blues", "W. C. Handy", "Blues", 1914, 6),
    (
        "Las cuatro estaciones",
        "Antonio Vivaldi",
        "Barroco",
        1725,
        12,
    ),
    (
        "Conciertos de Brandeburgo, grabados en una sola toma en la vieja capilla del conservatorio",
        "Johann Sebastian Bach y la Orquesta de Cámara de los Antiguos Alumnos",
        "Barroco",
        1721,
        18,
    ),
];

const DE_DEBUSSY: [&str; 4] = ["Prélude", "Menuet", "Clair de lune", "Passepied"];

const LETRA: &str = "[00:04.00]Cuando la marea calla junto al muro del puerto\n\
[00:09.00]los faroles se van solos por la bahía\n\
[00:14.00]Siento que viene un buen día en el viento\n\
[00:19.50]y cada onda contesta con tu nombre\n\
[00:25.00]Quédate un poco, que el color se apaga\n\
[00:31.00]deja la brújula en la barandilla\n\
[00:37.00]no hay adónde llegar más deprisa esta noche\n\
[00:44.00]\n\
[00:52.00]Cuando la marea vuelva a la orilla\n\
[00:58.00]los faroles sabrán volver también";

fn cancion(ruta: String, e: Etiquetas, anadida: i64) -> Cancion {
    Cancion {
        pieza: Pieza {
            ruta: PathBuf::from(ruta),
            tamano: 30_000_000,
            modificado: 1,
            ..Pieza::default()
        },
        e: Some(e),
        anadida,
        ..Cancion::default()
    }
}

fn biblioteca() -> Vec<Cancion> {
    let mut fichas = Vec::new();
    let ahora = musica::ahora_unix();
    for (n, (album, artista, genero, ano, cuantas)) in DISCOS.iter().enumerate() {
        for i in 1..=*cuantas {
            let titulo = if n == 0 {
                DE_DEBUSSY[i - 1].to_owned()
            } else {
                format!("{} n.º {i}", album.split(',').next().unwrap_or(album))
            };
            let e = Etiquetas {
                titulo: Some(titulo),
                artista: Some((*artista).to_owned()),
                album: Some((*album).to_owned()),
                genero: Some((*genero).to_owned()),
                ano: Some(*ano),
                pista: Some(i as u32),
                duracion: 131.0 + (i * 37 % 190) as f64,
                con: Some(Vec::new()),
                formato: "FLAC".into(),
                muestreo: Some(96_000),
                bits: Some(24),
                ganancia: Ganancia {
                    cancion: Some(-6.0),
                    disco: Some(-5.5),
                },
                ..Etiquetas::default()
            };
            let mut c = cancion(
                format!("/Musica/{album}/{i:02}.flac"),
                e,
                ahora - (n as i64) * 86_400 * 9,
            );
            c.oida = Oida {
                veces: (i * 7 % 5) as u32,
                favorita: i == 3,
                ultima: ahora - 86_400,
                ..Oida::default()
            };
            fichas.push(c);
        }
    }
    for (titulo, archivo, autor, lee, horas, por) in [
        (
            "El Quijote, primera parte",
            "El Quijote - Libro 1 - El Quijote, primera parte",
            "Miguel de Cervantes",
            "Alba Neri",
            18.0,
            0.31,
        ),
        (
            "Platero y yo",
            "Platero y yo",
            "Juan Ramón Jiménez",
            "",
            3.2,
            0.0,
        ),
        (
            "La Regenta",
            "La Regenta",
            "Leopoldo Alas, «Clarín»",
            "Tomás Neri",
            34.5,
            0.72,
        ),
    ] {
        let e = Etiquetas {
            titulo: Some(titulo.into()),
            artista: Some(autor.into()),
            album: Some(titulo.into()),
            genero: Some("Audiolibro".into()),
            compositor: (!lee.is_empty()).then(|| lee.into()),
            duracion: horas * 3_600.0,
            formato: "AAC".into(),
            caudal: Some(64),
            ..Etiquetas::default()
        };
        let mut c = cancion(format!("/Libros/{archivo}.m4b"), e, ahora);
        c.oida.segundo = horas * 3_600.0 * por;
        c.oida.ultima = if por > 0.0 { ahora - 7_200 } else { 0 };
        fichas.push(c);
    }
    fichas
}

/// Pone unas canciones como las pondría la app: en la Biblioteca, y de ahí en la música.
/// Las canciones de una escena no están en el almacén: si al ponerlas se miraran, llegarían las de allí, que no son.
fn poner(s: &mut State, mut fichas: Vec<Cancion>) {
    s.musica.leida = false;
    let de_la_biblioteca = fichas
        .iter_mut()
        .zip(1..)
        .map(|(c, id)| {
            c.pieza.id = id;
            let e = Elemento {
                id,
                ruta: c.pieza.ruta.clone(),
                en_carpeta: true,
                tamano: c.pieza.tamano,
                modificado: c.pieza.modificado,
                anadido: c.anadida,
                favorito: c.oida.favorita,
                ..Elemento::default()
            };
            let l = Lectura::de(&e.ruta, false, &[]);
            Ficha::nueva(e, l)
        })
        .collect();
    s.biblioteca.poner_fichas(Arc::new(de_la_biblioteca));
    crate::biblioteca::poner_al_dia_ya(s);
    musica::ir_a_su_seccion(s);
    s.preferencias.biblioteca.desplegada = true;
    s.foco = None;
    s.musica.leida = true;
    s.musica.fichas = fichas.into_iter().map(Arc::new).collect();
    musica::dar_por_miradas(s);
}

/// Una carátula de mentira con degradado, para ver una de verdad entre las de puntos.
fn caratula(s: &mut State, album: &str, [r, g, b]: [u32; 3]) {
    const LADO: u32 = 240;
    let rgb = (0..LADO * LADO)
        .flat_map(|i| {
            let (x, y) = (i % LADO, i / LADO);
            let luz = 90 + (x + y) * 110 / (2 * LADO);
            let aro = (x.abs_diff(120).pow(2) + y.abs_diff(120).pow(2)).isqrt() / 14 % 2 == 0;
            let luz = if aro { luz } else { luz * 3 / 4 };
            [r, g, b].map(|c| (c * luz / 200).min(255) as u8)
        })
        .collect();
    let imagen = Imagen {
        ancho: LADO,
        alto: LADO,
        rgb,
    };
    let clave = s
        .musica
        .indice
        .albumes
        .iter()
        .find(|a| a.titulo == album)
        .map(|a| clave_de_caratula(&a.clave));
    if let Some(clave) = clave {
        s.caratulas.poner_de_muestra(&clave, Some(&imagen));
    }
}

/// La sección, con música.
pub fn discos(s: &mut State) {
    super::equipo(s);
    poner(s, biblioteca());
    musica::reagrupar(s);
    s.musica.listas = vec![
        Lista {
            id: 1,
            nombre: "Para leer".into(),
            rutas: s
                .musica
                .fichas
                .iter()
                .take(9)
                .map(|c| c.pieza.ruta.clone())
                .chain([PathBuf::from("/Musica/ya no está.mp3")])
                .collect(),
            ..Lista::default()
        },
        Lista {
            id: 2,
            nombre: "Barroco que aún no he oído".into(),
            reglas: Some(Reglas {
                genero: "Barroco".into(),
                sin_oir: true,
                ..Reglas::default()
            }),
            ..Lista::default()
        },
    ];
    caratula(s, "Nocturnos", [90, 130, 210]);
    caratula(s, "Suite española", [220, 110, 70]);
}

fn con_cola(s: &mut State, album: &str, puesto: usize) {
    let suyas = s
        .musica
        .indice
        .albumes
        .iter()
        .chain(&s.musica.indice.libros)
        .find(|a| a.titulo == album)
        .map(|a| a.canciones.clone())
        .unwrap_or_default();
    let mut temas: Vec<Tema> = listas::temas(s, &suyas);
    let otras: Vec<usize> = s
        .musica
        .indice
        .canciones
        .iter()
        .copied()
        .skip(20)
        .take(9)
        .collect();
    temas.extend(listas::temas(s, &otras));
    s.musica.cola.poner(temas, puesto);
}

/// Suena algo, con su onda.
fn suena(s: &mut State, album: &str, puesto: usize, segundo: f64) {
    con_cola(s, album, puesto);
    let Some(t) = s.musica.cola.actual().cloned() else {
        return;
    };
    let mut v = Viendo::nuevo(7, "suyo:/x", 0, &t.pieza.ruta);
    v.tema = Some(t.n);
    v.titulo.clone_from(&t.titulo);
    v.pistas = vec![Pista {
        id: 1,
        tipo: Tipo::Audio,
        titulo: None,
        idioma: None,
        codec: Some("flac".into()),
        perfil: None,
        flujo: Some(0),
        canales: Some(2),
        origen: None,
        puesta: true,
        segunda: false,
        forzada: false,
        para_sordos: false,
        para_ciegos: false,
        medida: None,
    }];
    v.mostrar(segundo, t.dura.unwrap_or(200.0), 1.0);
    s.viendo = Some(v);
    s.musica.onda.esperar(&t.pieza.ruta);
    s.musica.onda.poner(&t.pieza.ruta, Some(Onda::de_muestra()));
    s.musica.mar.de_muestra();
}

fn con_letra(s: &mut State) {
    s.musica.letra.letra = Letra::leer(LETRA);
    s.musica.letra.de = Some(DeDonde::AlLado);
    s.musica.letra.latir(15.0);
}

/// A toda ventana, con la letra.
pub fn entera(s: &mut State) {
    discos(s);
    suena(s, "Suite Bergamasque", 2, 21.0);
    con_letra(s);
    s.musica.sitio = Sitio::Entera;
}

pub fn entera_con_foto(s: &mut State) {
    discos(s);
    suena(s, "Nocturnos", 1, 15.0);
    con_letra(s);
    s.musica.sitio = Sitio::Entera;
}

pub fn entera_en_pausa(s: &mut State) {
    entera(s);
    s.musica.mar = Default::default();
    if let Some(v) = &mut s.viendo {
        v.pausa = true;
    }
}

pub fn entera_cola(s: &mut State) {
    entera(s);
    s.musica.panel = Panel::Cola;
    s.musica.panel_abierto = true;
}

/// Alguien está cambiando de sitio la tercera.
pub fn entera_ordenando(s: &mut State) {
    entera_cola(s);
    let n = s.musica.cola.temas().get(5).map_or(0, |t| t.n);
    s.musica.vista.arrastre = Some((n, 5, -112.0));
}

pub fn entera_sin_letra(s: &mut State) {
    entera(s);
    s.musica.letra = Default::default();
    s.musica.panel_abierto = true;
}

/// Con la letra abierta en estrecho.
pub fn entera_letra_abierta(s: &mut State) {
    entera(s);
    s.musica.panel_abierto = true;
}

pub fn entera_sonido(s: &mut State) {
    entera(s);
    s.preferencias.musica.bandas = musica::CURVAS[4].1;
    s.preferencias.musica.fundido = 4.0;
    s.musica.desplegado = Some(Desplegado::Sonido);
}

pub fn entera_dormir(s: &mut State) {
    entera(s);
    musica::dormir_en(s, 30);
    s.musica.desplegado = Some(Desplegado::Dormir);
}

pub fn libro(s: &mut State) {
    discos(s);
    suena(s, "El Quijote, primera parte", 0, 20_100.0);
    s.musica.sitio = Sitio::Entera;
    if let Some(v) = &mut s.viendo {
        v.capitulos = (0..52)
            .map(|i| {
                Capitulo {
                titulo: match i {
                    0 => Some("Prólogo".into()),
                    8 => Some(
                        "Del buen suceso que el valeroso don Quijote tuvo en la espantable y jamás \
                         imaginada aventura de los molinos de viento"
                            .into(),
                    ),
                    _ => None,
                },
                desde: f64::from(i) * 1_246.0,
            }
            })
            .collect();
    }
    s.musica.panel_abierto = true;
}

/// La barra, mientras se mira otra cosa.
pub fn barra(s: &mut State) {
    entera(s);
    s.musica.sitio = Sitio::Barra;
}

pub fn barra_cola(s: &mut State) {
    barra(s);
    s.musica.desplegado = Some(Desplegado::Cola);
}

/// La app recién abierta: la cola de ayer, en pausa y sin ningún reproductor.
pub fn barra_de_ayer(s: &mut State) {
    barra(s);
    s.viendo = None;
    s.musica.onda = Default::default();
    s.musica.segundo = 61.0;
    s.pantalla = Pantalla::Buscar;
}

/// En su ventana: `--window musica`.
pub fn ventanita(s: &mut State) {
    barra(s);
    s.musica.sitio = Sitio::Ventanita;
    musica::ventanita_de_muestra(s);
}

fn en(s: &mut State, pestana: Pestana) {
    discos(s);
    listas::mirar(s, pestana);
}

pub fn artistas(s: &mut State) {
    en(s, Pestana::Artistas);
}

pub fn canciones(s: &mut State) {
    barra(s);
    listas::mirar(s, Pestana::Canciones);
    let elegidas: Vec<PathBuf> = s
        .musica
        .indice
        .canciones
        .iter()
        .skip(3)
        .take(2)
        .map(|i| s.musica.fichas[*i].pieza.ruta.clone())
        .collect();
    s.musica.vista.elegidas = elegidas.into_iter().collect();
    crate::biblioteca::al_lado::reflejar(s);
}

/// Una elegida, con su ficha al lado.
pub fn una_cancion(s: &mut State) {
    canciones(s);
    s.musica.vista.elegidas.pop_last();
    crate::biblioteca::al_lado::reflejar(s);
    let suya = s.biblioteca.elegidas.first().cloned();
    s.biblioteca.abierta = suya;
}

pub fn generos(s: &mut State) {
    en(s, Pestana::Generos);
}

pub fn decadas(s: &mut State) {
    generos(s);
    listas::mirar_por(s, Junta::Decadas);
}

/// Dos discos dicen quién los escribió, y uno de ellos, que fueron dos.
pub fn compositores(s: &mut State) {
    generos(s);
    for (c, quien) in s.musica.fichas.iter_mut().zip(
        ["Claude Debussy"; 4]
            .into_iter()
            .chain(["Chopin/Liszt"; 21]),
    ) {
        if let Some(e) = &mut Arc::make_mut(c).e {
            e.compositor = Some(quien.to_owned());
        }
    }
    s.musica.indice = std::rc::Rc::new(musica::Indice::nuevo(&s.musica.fichas));
    listas::mirar_por(s, Junta::Compositores);
}

pub fn las_listas(s: &mut State) {
    en(s, Pestana::Listas);
}

pub fn libros(s: &mut State) {
    en(s, Pestana::Audiolibros);
}

fn con_podcast(s: &mut State) {
    use crate::musica::podcast::{Seguido, Ultimo};
    en(s, Pestana::Podcast);
    // «hace 3 días» se cuenta desde hoy: con una fecha fija cambiaría la captura.
    let hace = |dias: i64, minutos: u32| Ultimo {
        publicado: Some(crate::consultor::ahora() - dias * 86_400),
        duracion: Some(minutos * 60),
    };
    let uno = |titulo: &str, autor: Option<&str>| Seguido {
        url: format!("https://p.example/{titulo}"),
        titulo: titulo.to_owned(),
        autor: autor.map(str::to_owned),
        imagen: None,
        radio: autor.is_none(),
        ultimo: None,
        empezados: std::collections::BTreeMap::new(),
    };
    s.musica.podcast.seguidos = vec![
        Seguido {
            ultimo: Some(hace(3, 52)),
            ..uno("Mareas y faros", Some("Radio Marejada"))
        },
        uno("Radio Marejada, jazz", None),
        uno(
            "Ciencia de andar por casa, un programa con un nombre larguísimo",
            Some("Ana Ruiz y Luis Peña"),
        ),
    ];
}

pub fn podcast(s: &mut State) {
    con_podcast(s);
}

pub fn podcast_buscando(s: &mut State) {
    use crate::musica::podcast::Buscando;
    con_podcast(s);
    let hallado = |titulo: &str, autor: &str| undaload_sources::podcast::Hallado {
        titulo: titulo.to_owned(),
        autor: Some(autor.to_owned()),
        imagen: None,
        canal: "https://p.example/canal".to_owned(),
    };
    s.musica.podcast.escrito = rune::TextEdit::new("faros");
    s.musica.podcast.buscando = Buscando::Hallados(vec![
        hallado("Faros del norte", "Costa FM"),
        hallado("El último farero", "Marta Soler"),
    ]);
}

pub fn podcast_abierto(s: &mut State) {
    use undaload_sources::podcast::{Episodio, Programa};
    con_podcast(s);
    let suyo = s.musica.podcast.seguidos[0].clone();
    let episodio = |i: i64| Episodio {
        titulo: match i {
            0 => "La noche en que se apagó el faro, y todo lo que pasó después en el pueblo"
                .to_owned(),
            i => format!("Capítulo {}: las mareas vivas", 24 - i),
        },
        url: format!("https://p.example/{i}.mp3"),
        tamano: Some(48_000_000),
        publicado: Some(1_796_000_000 - i * 604_800),
        duracion: Some(3_120 + 60 * i as u32),
        ..Episodio::default()
    };
    let programa = Programa {
        titulo: suyo.titulo.clone(),
        autor: suyo.autor.clone(),
        descripcion: "Historias de la costa contadas por quienes viven en ella: fareros, pescadores y gente que mira \
                      el mar todos los días."
            .to_owned(),
        imagen: None,
        episodios: (0..24).map(episodio).collect(),
        ..Programa::default()
    };
    s.musica
        .podcast
        .programas
        .insert(suyo.url.clone(), Some(Ok(programa)));
    s.musica.podcast.abierto = Some(suyo.url);
}

pub fn disco(s: &mut State) {
    barra(s);
    let clave = s
        .musica
        .indice
        .albumes
        .iter()
        .find(|a| a.titulo == "Suite Bergamasque")
        .map(|a| a.clave.clone())
        .unwrap_or_default();
    listas::abrir(s, Abierta::Album(clave));
}

pub fn vacia(s: &mut State) {
    super::equipo(s);
    poner(s, Vec::new());
}

pub fn lista_nueva(s: &mut State) {
    las_listas(s);
    let sola = s.musica.listas[1].clone();
    listas::escribir(s, sola);
}

pub fn etiquetas(s: &mut State) {
    discos(s);
    let ruta = s.musica.fichas[2].pieza.ruta.clone();
    etiquetar::editar(s, &[ruta]);
    if let Some(e) = &mut s.musica.edicion {
        e.filas[0].texto = rune::TextEdit::new("Claro de luna");
        e.filas[4].texto = rune::TextEdit::new("Impresionismo");
    }
}

pub fn etiquetas_de_varias(s: &mut State) {
    discos(s);
    let rutas: Vec<PathBuf> = s
        .musica
        .fichas
        .iter()
        .take(9)
        .map(|c| c.pieza.ruta.clone())
        .collect();
    etiquetar::editar(s, &rutas);
    if let Some(e) = &mut s.musica.edicion {
        e.filas[3].texto = rune::TextEdit::new("Piano");
        e.compartidas = 4;
    }
}

/// Diez mil canciones, para medir.
pub fn diez_mil(s: &mut State) {
    discos(s);
    let base = biblioteca();
    let todas = (0..10_000)
        .map(|i| {
            let mut c = base[i % 80].clone();
            c.pieza.ruta = format!("/Musica/{}/{i:05}.flac", i / 12).into();
            if let Some(e) = &mut c.e {
                e.album = Some(format!("Disco {}", i / 12));
                e.genero = Some(
                    ["Rock", "Jazz", "Clásica", "Electrónica", "Pop", "Salsa"][i / 12 % 6].into(),
                );
            }
            c
        })
        .collect();
    poner(s, todas);
    musica::agrupar_ya(s);
}
