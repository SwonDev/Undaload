//! Lo que cuenta una fuente de un resultado, dentro de su ficha: un programa con sus versiones, un libro y un audiolibro.

use undaload_sources::explorar::Escrito;
use undaload_sources::por_dentro::{Parte, Pista, PorDentro, Publicada, Que, Resena};
use undaload_sources::{Category, SourceKind};

use super::{recordar, resultado};
use crate::state::{Respuesta, Resultado, State};
use crate::vista::vistazo::Contenido;

const CAPTURA: &str = "https://raw.githubusercontent.com/oleaje/marea/main/docs/ventana.png";
const OTRA: &str = "https://raw.githubusercontent.com/oleaje/marea/main/docs/ajustes.png";

/// Algo que da su web, sin gente que lo comparta.
fn de_su_web(titulo: &str, fuente: SourceKind, categoria: Category, web: &str) -> Resultado {
    let mut r = resultado(titulo, fuente, categoria, 0, 0);
    (r.hit.infohash, r.hit.magnet, r.hit.torrent_url) = (None, None, None);
    (r.hit.seeders, r.hit.leechers, r.hit.size) = (None, None, None);
    r.hit.source_url = Some(web.to_owned());
    r
}

fn abrir(s: &mut State, busca: &str, r: Resultado, contenido: Option<Contenido>) {
    let categoria = r.hit.category;
    super::con_busqueda(s, busca, vec![r.clone()], Respuesta::Lista(1));
    s.categoria = Some(categoria);
    let clave = r.clave();
    s.abrir_ficha(&r);
    if let Some(c) = contenido {
        s.detalle_vistazo.insert(clave, c);
    }
}

fn versiones() -> Vec<Publicada> {
    [("v3.2.0-beta", 14, true), ("v3.1.6", 9, false), ("v3.1.5", 8, false), ("v3.1.4", 8, false), ("v3.1.3", 8, false)]
        .iter()
        .enumerate()
        .map(|(i, (nombre, mib, de_prueba))| Publicada {
            nombre: (*nombre).to_owned(),
            fecha: Some(1_798_300_000 - i as i64 * 604_800),
            tamano: Some(mib << 20),
            novedades: Escrito::Markdown(
                "## Novedades\n- Vista previa en el módulo de sensores\n- Los avisos se pueden dejar puestos al recuperarse\n\n\
                 ## Arreglos\n- La gráfica de red ya respeta la escala fija\n- Vuelven las columnas de lectura y escritura"
                    .to_owned(),
            ),
            de_prueba: *de_prueba,
        })
        .collect()
}

fn el_programa(s: &mut State, entera: bool, con_imagenes: bool, llegado: bool) {
    super::programas(s);
    let marea = super::del_catalogo(
        SourceKind::GitHub,
        "oleaje",
        "marea",
        "Mira cómo va tu Mac desde la barra de menús",
    );
    let contenido = llegado.then(|| {
        Contenido::de(
            PorDentro {
                textos: vec![(
                    Que::Cuenta,
                    Escrito::Markdown(
                        "# Marea\n\nUn vigilante del sistema para la **barra de menús**.\n\n## Qué enseña\n\n- Procesador y \
                         gráfica\n- Memoria\n- Disco y red\n- Batería\n\n## Cómo se instala\n\nTambién con Homebrew:\n\n\
                         ```\nbrew install marea\n```\n\nMás en [su web](https://example.org/marea)."
                            .to_owned(),
                    ),
                )],
                versiones: versiones(),
                imagenes: if con_imagenes {
                    vec![CAPTURA.to_owned(), OTRA.to_owned()]
                } else {
                    Vec::new()
                },
                ..PorDentro::default()
            },
            (Vec::new(), 0),
        )
    });
    s.lengua = crate::lengua::DelMac::de_muestra(undaload_engines::lengua::Idiomas::default());
    super::abrir_del_catalogo(s, marea, "3.1.6", vec![super::adjunto("Marea.dmg", 9)]);
    let r = s.abierto.clone();
    if let (Some(r), Some(c)) = (r, contenido) {
        s.detalle_vistazo.insert(r.clave(), c);
    }
    for (i, url) in [CAPTURA, OTRA].into_iter().enumerate() {
        s.caratulas
            .poner_ejemplo_de_muestra(url, &recordar::estampa(i + 2));
    }
    s.entera_desde = entera.then_some(true);
}

/// Un programa de GitHub con capturas, versiones y lo que cambia en cada una.
pub(super) fn programa(s: &mut State) {
    el_programa(s, false, true, true);
}

pub(super) fn programa_entera(s: &mut State) {
    el_programa(s, true, true, true);
}

/// Recién abierta: su hueco ya está.
pub(super) fn programa_llega(s: &mut State) {
    el_programa(s, false, true, false);
}

/// Su LÉEME no trae ninguna imagen.
pub(super) fn programa_sin_capturas(s: &mut State) {
    el_programa(s, false, false, true);
}

fn el_libro(s: &mut State, entera: bool, llegado: bool) {
    let mut r = de_su_web(
        "Fortunata y Jacinta: dos historias de casadas",
        SourceKind::Gutenberg,
        Category::Libros,
        "https://www.gutenberg.org/ebooks/17013",
    );
    r.hit.descarga_directa = Some("https://www.gutenberg.org/ebooks/17013.epub3.images".to_owned());
    r.hit.idioma = undaload_sources::idioma::Idioma::Castellano;
    r.hit.procedencia.autor = Some("Benito Pérez Galdós".to_owned());
    let parte = |titulo: &str, capitulos: &[&str]| Parte {
        titulo: titulo.to_owned(),
        capitulos: capitulos.iter().map(|c| (*c).to_owned()).collect(),
    };
    let otra = |titulo: &str, n: u32| {
        let mut h = r.hit.clone();
        h.title = titulo.to_owned();
        h.source_url = Some(format!("https://www.gutenberg.org/ebooks/{n}"));
        h
    };
    let contenido = llegado.then(|| {
        Contenido::de(
            PorDentro {
                textos: vec![(
                    Que::DeQueVa,
                    Escrito::Markdown(
                        "Set in Madrid during the second half of the nineteenth century, it tells the intertwined lives of two \
                         women from different social classes united by tragic destiny. Fortunata, a young woman from the lower \
                         classes, and Jacinta, a sensitive member of the upper class, orbit around each other in a tale \
                         populated by over a hundred vividly drawn characters."
                            .to_owned(),
                    ),
                )],
                resumen_de_programa: true,
                comienzo: "Las noticias más remotas que tengo de la persona que lleva este nombre me las ha dado Jacinto María \
                           Villalonga, y alcanzan al tiempo en que este amigo mío y el otro y el de más allá, Zalamero, \
                           Joaquinito Pez, Alejandro Miquis, iban a las aulas de la Universidad. No cursaban todos el mismo año, \
                           y aunque se reunían en la cátedra de Camús, separábanse en la de Derecho Romano: el chico de Santa \
                           Cruz era discípulo de Novar, y Villalonga de Coronado.\n\nNi tenían todos el mismo grado de \
                           aplicación: Zalamero, juicioso y circunspecto como pocos, era de los que se ponen en la primera fila \
                           de bancos, mirando con faz complacida al profesor mientras explica, y haciendo con la cabeza \
                           discretas señales de asentimiento a todo lo que dice."
                    .to_owned(),
                indice: vec![
                    parte(
                        "Parte primera",
                        &[
                            "Juanito Santa Cruz",
                            "Santa Cruz y Arnaiz. Vistazo histórico sobre el comercio matritense",
                            "Estupiñá",
                            "Perdición y salvamento del Delfín",
                            "Viaje de novios",
                            "Más y más pormenores referentes a esta ilustre familia",
                            "Guillermina, virgen y fundadora",
                        ],
                    ),
                    parte("Parte segunda", &["Maximiliano Rubín", "Afanes y contratiempos de un redentor"]),
                    parte("Parte tercera", &["Costumbres turcas", "La restauración vencedora"]),
                    parte("Parte cuarta", &["En la calle del Ave-María", "Insomnio"]),
                    parte("Apéndice", &["Notas"]),
                ],
                licencia: Some("Public domain in the USA.".to_owned()),
                al_mes: Some(2_679),
                etiquetas: ["Married women", "Social life and customs", "Novels"].map(str::to_owned).to_vec(),
                datos: vec![
                    ("Autor", "Benito Pérez Galdós, 1843-1920".to_owned()),
                    ("Preparado por", "Chuck Greif".to_owned()),
                ],
                ..PorDentro::default()
            },
            (
                vec![otra("Marianela", 17_340), otra("Misericordia", 21_831), otra("Trafalgar", 16_961)],
                62,
            ),
        )
    });
    s.lengua = crate::lengua::DelMac::de_muestra(undaload_engines::lengua::Idiomas::default());
    abrir(s, "fortunata y jacinta", r, contenido);
    s.entera_desde = entera.then_some(true);
}

pub(super) fn libro(s: &mut State) {
    el_libro(s, false, true);
}

/// Con su portada de verdad, que tapa la de puntos.
pub(super) fn libro_con_portada(s: &mut State) {
    el_libro(s, false, true);
    let r = s.abierto.clone().expect("la ficha del libro");
    let url = crate::consultor::portada_de_gutenberg(&r).expect("la portada de un libro");
    // Un trozo del paisaje, con la forma de una portada.
    let entera = recordar::estampa(5);
    let (fila, ancho) = (entera.ancho as usize * 3, entera.alto * 2 / 3);
    let rgb = entera
        .rgb
        .chunks_exact(fila)
        .flat_map(|f| &f[..ancho as usize * 3])
        .copied()
        .collect();
    let portada = undaload_reproductor::Imagen {
        ancho,
        alto: entera.alto,
        rgb,
    };
    s.caratulas.poner_ejemplo_de_muestra(&url, &portada);
}

pub(super) fn libro_entera(s: &mut State) {
    el_libro(s, true, true);
}

pub(super) fn libro_llega(s: &mut State) {
    el_libro(s, false, false);
}

/// Un audiolibro, con sus capítulos y lo que dice quien lo ha oído.
fn el_audiolibro(s: &mut State, entera: bool) {
    let mut r = de_su_web(
        "Don Quijote, Volume 1",
        SourceKind::LibriVox,
        Category::Libros,
        "https://archive.org/details/don_quijote_vol1_0706_librivox",
    );
    r.hit.descarga_directa =
        Some("https://archive.org/compress/don_quijote_vol1_0706_librivox".to_owned());
    r.hit.size = Some(1_220 << 20);
    r.hit.idioma = undaload_sources::idioma::Idioma::Castellano;
    r.hit.procedencia.licencia = Some("Dominio público (LibriVox)".to_owned());
    r.hit.procedencia.autor = Some("Miguel de Cervantes Saavedra".to_owned());
    let pistas = (1..=37)
        .map(|i| Pista {
            titulo: format!("{i:02}: Capítulo {i}"),
            segundos: Some(900 + i * 37),
            url: format!(
                "https://archive.org/download/don_quijote_vol1_0706_librivox/{i:02}_64kb.mp3"
            ),
        })
        .collect();
    let opina = |titulo: &str, texto: &str, nota| Resena {
        quien: "Lectora de ejemplo".to_owned(),
        nota,
        titulo: titulo.to_owned(),
        texto: texto.to_owned(),
        fecha: Some(1_240_000_000),
    };
    let mut contenido = Contenido::de(
        PorDentro {
            textos: vec![(
                Que::Cuenta,
                Escrito::Html(
                    "<i>Don Quijote de la Mancha</i> es una de las obras cumbre de la literatura. Lo leen varias personas \
                     voluntarias.<br><br>Grabado por LibriVox."
                        .to_owned(),
                ),
            )],
            pistas,
            etiquetas: ["librivox", "aventuras", "clásicos"].map(str::to_owned).to_vec(),
            resenas: vec![
                opina("Muy buena", "Se oye bien y la lectura es clara.", Some(5)),
                opina("Una pregunta", "¿Está también la segunda parte?", None),
                opina("Para el coche", "Los capítulos vienen sueltos y es fácil seguir por donde se iba.", Some(4)),
            ],
            nota: Some((4.5, 2)),
            datos: vec![("Año", "2007".to_owned()), ("Duración", "21:10:20".to_owned())],
            ..PorDentro::default()
        },
        (Vec::new(), 0),
    );
    contenido.audio = contenido.dentro.pistas.first().map(|p| p.url.clone());
    s.lengua = crate::lengua::DelMac::de_muestra(undaload_engines::lengua::Idiomas::default());
    abrir(s, "don quijote", r, Some(contenido));
    s.entera_desde = entera.then_some(true);
}

pub(super) fn audiolibro(s: &mut State) {
    el_audiolibro(s, false);
}

pub(super) fn audiolibro_entera(s: &mut State) {
    el_audiolibro(s, true);
}
