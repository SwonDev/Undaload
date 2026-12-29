//! Lo que se escribe se vuelve a leer con los lectores de siempre: tiene que decir lo mismo.

use std::io::{Cursor, Read as _};

use super::*;
use crate::modelo::{Capitulo, Punto, Recurso};
use crate::{Lectura, leer};

/// Un JPEG de un punto, lo justo para que se reconozca y se sepa lo que mide.
const JPEG: &[u8] = &[
    0xff, 0xd8, 0xff, 0xc0, 0, 11, 8, 0, 9, 0, 7, 1, 1, 0x11, 0, 0xff, 0xd9,
];
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x07\0\0\0\x09\x08\x02\0\0\0";

fn p(texto: &str) -> Parrafo {
    Parrafo {
        texto: texto.to_owned(),
        ..Parrafo::default()
    }
}

fn en(capitulo: u32, bloque: u32) -> Sitio {
    Sitio {
        capitulo,
        bloque,
        byte: 0,
    }
}

fn celda(texto: &str) -> Celda {
    Celda {
        enlaces: Vec::new(),
        texto: texto.to_owned(),
        cabecera: true,
        ancho: 1,
    }
}

fn libro() -> Libro {
    let con_estilo = Parrafo {
        tramos: vec![
            Tramo {
                de: 3,
                a: 6,
                estilo: estilo::CURSIVA,
            },
            Tramo {
                de: 7,
                a: 9,
                estilo: estilo::NEGRITA | estilo::CURSIVA,
            },
        ],
        enlaces: vec![Enlace {
            de: 10,
            a: 15,
            destino: Destino::Dentro(en(1, 1)),
            nota: true,
        }],
        ..p("La mar en calma & «sin <nadie>»")
    };
    let punto = |marca: &str, texto: &str| {
        Bloque::Parrafo(Parrafo {
            clase: Clase::Punto(0),
            marca: Some(marca.to_owned()),
            ..p(texto)
        })
    };
    Libro {
        titulo: Some("El faro & la ría".to_owned()),
        autores: vec!["Ana Ría".to_owned(), "Leo Mar".to_owned()],
        idioma: Some("es".to_owned()),
        capitulos: vec![
            Capitulo {
                bloques: vec![
                    Bloque::Parrafo(Parrafo {
                        clase: Clase::Titulo(1),
                        ..p("Capítulo I")
                    }),
                    Bloque::Parrafo(con_estilo),
                    punto("3.", "tres"),
                    punto("4.", "cuatro"),
                    Bloque::Imagen {
                        recurso: 0,
                        descripcion: "Un \"faro\"".to_owned(),
                    },
                    Bloque::Raya,
                    Bloque::Tabla(vec![["año", "ola"].map(celda).to_vec()]),
                ],
            },
            Capitulo {
                bloques: vec![
                    Bloque::Parrafo(p(
                        "Filepos=@000000001 no es una señal, ni filepos=@000000001.",
                    )),
                    Bloque::Parrafo(Parrafo {
                        clase: Clase::Nota,
                        ..p("1. Una nota.")
                    }),
                ],
            },
        ],
        indice: vec![
            Punto {
                titulo: "Capítulo I".to_owned(),
                nivel: 0,
                sitio: en(0, 0),
            },
            Punto {
                titulo: "Las notas".to_owned(),
                nivel: 3,
                sitio: en(1, 1),
            },
        ],
        recursos: vec![Recurso {
            nombre: "x".to_owned(),
            medida: None,
        }],
        portada: Some(0),
        ..Libro::default()
    }
}

fn hecho(libro: &Libro, en: Envase, foto: &'static [u8]) -> Vec<u8> {
    escribir(
        libro,
        en,
        &mut Material {
            imagen: &mut |_| Some(foto.to_vec()),
            seguir: &|| true,
            ahora: 1_766_620_800,
        },
    )
    .expect("se escribe")
}

fn leido(b: Vec<u8>, nombre: &str) -> Libro {
    match leer(&mut Cursor::new(b), nombre).expect("se lee") {
        Lectura::Libro(l) => *l,
        otro => panic!("{otro:?}"),
    }
}

fn textos(l: &Libro) -> Vec<&str> {
    let todos = l.capitulos.iter().flat_map(|c| &c.bloques);
    todos.filter_map(Bloque::texto).collect()
}

fn tablas(l: &Libro) -> Vec<&Bloque> {
    let todos = l.capitulos.iter().flat_map(|c| &c.bloques);
    todos.filter(|b| matches!(b, Bloque::Tabla(_))).collect()
}

/// A qué párrafo lleva el primer enlace, y a cuáles el índice.
fn destinos(l: &Libro) -> (Option<&str>, Vec<(&str, Option<&str>)>) {
    let en = |s: Sitio| {
        let c = l.capitulos.get(s.capitulo as usize)?;
        c.bloques.get(s.bloque as usize)?.texto()
    };
    let enlace = l
        .capitulos
        .iter()
        .flat_map(|c| &c.bloques)
        .find_map(|b| match b {
            Bloque::Parrafo(p) => match p.enlaces.first()?.destino {
                Destino::Dentro(s) => Some(s),
                Destino::Fuera(_) | Destino::Articulo { .. } => None,
            },
            _ => None,
        });
    let indice = l.indice.iter().map(|p| (p.titulo.as_str(), en(p.sitio)));
    (enlace.and_then(en), indice.collect())
}

#[test]
fn un_epub_dice_lo_mismo_que_el_libro_del_que_sale() {
    let l = leido(hecho(&libro(), Envase::Epub, PNG), "a.epub");
    assert_eq!(l.titulo.as_deref(), Some("El faro & la ría"));
    assert_eq!(l.autores, ["Ana Ría", "Leo Mar"]);
    assert_eq!((l.idioma.as_deref(), &*l.formato), (Some("es"), "EPUB 3"));
    assert_eq!(l.portada, Some(0));
    assert_eq!(l.recursos[0].medida, Some((7, 9)));
    // La portada va en su página: no salía al principio del libro.
    assert_eq!(l.capitulos.len(), 3);
    let original = libro();
    let (suyos, aqui) = (textos(&original), textos(&l));
    assert_eq!(aqui, suyos);
    assert_eq!(tablas(&l), tablas(&original));
    let Bloque::Parrafo(con_estilo) = &l.capitulos[1].bloques[1] else {
        panic!("es un párrafo");
    };
    let Bloque::Parrafo(antes) = &original.capitulos[0].bloques[1] else {
        panic!("es un párrafo");
    };
    assert_eq!(con_estilo.tramos, antes.tramos);
    assert!(con_estilo.enlaces[0].nota);
    let Bloque::Parrafo(punto) = &l.capitulos[1].bloques[2] else {
        panic!("es un párrafo");
    };
    assert_eq!(punto.marca.as_deref(), Some("3."));
    let (enlace, indice) = destinos(&l);
    assert_eq!(enlace, Some("1. Una nota."));
    assert_eq!(
        indice,
        [
            ("Capítulo I", Some("Capítulo I")),
            ("Las notas", Some("1. Una nota."))
        ]
    );
}

#[test]
fn un_epub_empieza_por_lo_que_lo_dice_y_no_cambia_de_una_vez_a_otra() {
    let uno = hecho(&libro(), Envase::Epub, JPEG);
    assert_eq!(&uno[30..58], b"mimetypeapplication/epub+zip");
    assert_eq!(uno, hecho(&libro(), Envase::Epub, JPEG));
    let mut z = zip::ZipArchive::new(Cursor::new(uno)).expect("un zip");
    let mut opf = String::new();
    z.by_name("libro/libro.opf")
        .expect("está")
        .read_to_string(&mut opf)
        .expect("texto");
    assert!(opf.contains("2025-12-25T00:00:00Z"), "{opf}");
    assert!(opf.contains("properties=\"cover-image\""), "{opf}");
}

#[test]
fn un_mobi_dice_lo_mismo_y_sus_enlaces_llevan_a_su_sitio() {
    let mut largo = libro();
    // Con varios trozos y letras de dos y tres bytes que caen justo en medio de dos.
    for i in 0..400 {
        largo.capitulos[0].bloques.push(Bloque::Parrafo(p(&format!(
            "Ñandú número {i}: «¿qué aña…?» y la misma frase otra vez, que se comprime."
        ))));
    }
    let l = leido(hecho(&largo, Envase::Mobi, JPEG), "a.mobi");
    assert_eq!(l.titulo.as_deref(), Some("El faro & la ría"));
    assert_eq!(l.autores, ["Ana Ría", "Leo Mar"]);
    assert_eq!((l.portada, l.recursos[0].medida), (Some(0), Some((7, 9))));
    let (suyos, aqui) = (textos(&largo), textos(&l));
    // Detrás va el índice, que un Kindle abre desde su menú.
    assert_eq!(aqui[..suyos.len()], suyos[..]);
    assert_eq!(aqui[suyos.len()..], ["Índice", "Capítulo I", "Las notas"]);
    assert_eq!(destinos(&l).0, Some("1. Una nota."));
    let del_indice = l.capitulos.last().expect("hay").bloques.last();
    let Some(Bloque::Parrafo(ultimo)) = del_indice else {
        panic!("es un párrafo");
    };
    let Destino::Dentro(s) = ultimo.enlaces[0].destino else {
        panic!("va dentro");
    };
    let suyo = &l.capitulos[s.capitulo as usize].bloques[s.bloque as usize];
    assert_eq!(suyo.texto(), Some("1. Una nota."));
}

#[test]
fn un_kobo_recibe_las_mismas_frases() {
    let b = hecho(&libro(), Envase::Kepub, JPEG);
    let l = leido(b.clone(), "a.kepub.epub");
    let original = libro();
    assert_eq!(textos(&l), textos(&original));
    let mut z = zip::ZipArchive::new(Cursor::new(b)).expect("un zip");
    let mut pagina = String::new();
    z.by_name("libro/texto/p0002.xhtml")
        .expect("está")
        .read_to_string(&mut pagina)
        .expect("texto");
    assert!(
        pagina.contains("class=\"koboSpan\" id=\"kobo.2.2\""),
        "{pagina}"
    );
    // Otra cosa que no sea un EPUB no se toca.
    let mobi = hecho(&original, Envase::Mobi, JPEG);
    assert!(para_kobo(&mut Cursor::new(mobi), &|| true).is_err());
}

#[test]
fn sin_letras_no_hay_libro_y_se_puede_dejar_a_medias() {
    let mut con = Material {
        imagen: &mut |_| None,
        seguir: &|| false,
        ahora: 0,
    };
    assert_eq!(
        escribir(&Libro::default(), Envase::Epub, &mut con),
        Err(Falla::Vacio)
    );
    for en in [Envase::Epub, Envase::Kepub, Envase::Mobi] {
        assert!(escribir(&libro(), en, &mut con).is_err(), "{en:?}");
    }
}

#[test]
fn los_dias_se_cuentan_bien() {
    for (segundos, dia) in [
        (0, (1970, 1, 1)),
        (951_782_400, (2000, 2, 29)),
        (1_766_620_800, (2025, 12, 25)),
        (-86_400, (1969, 12, 31)),
    ] {
        assert_eq!(dia_de(segundos), dia);
    }
}
