//! La Biblioteca con datos fijos: vacía, con tres cosas, con diez mil, y cada cosa que le puede pasar a un
//! archivo.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use rune::TextEdit;
use undaload_engines::biblioteca::duplicados::{Copia, Iguales};
use undaload_engines::manager::Papelera;
use undaload_engines::servidores::{Certificado, Hallado, Pega, Servidor, Tipo};
use undaload_engines::store::{Coleccion, Elemento, Marca};

use crate::biblioteca::acciones::{self, Cuadro};
use crate::biblioteca::aparte::Aparte;
use crate::biblioteca::organizar::{self, Propuesta};
use crate::biblioteca::repetidos::Paso;
use crate::biblioteca::{self, Clase, Ficha, Lectura, Sitio, Vista, obras};
use crate::servidores;
use crate::state::{Dialogo, Pantalla, State};
use crate::visor;

const BASE: &str = "/yo/Descargas/Undaload";
const AHORA: i64 = 1_798_000_000;
const DIA: i64 = 86_400;

/// Unos cuantos de cada clase, con nombres de verdad: libres o de dominio público.
const OBRAS: [(&str, u64); 34] = [
    ("Películas/Metropolis.1927.2160p.BluRay.mkv", 8_400_000_000),
    ("Películas/Nosferatu.1922.1080p.mkv", 3_200_000_000),
    (
        "Películas/El maquinista de La General (1926).mp4",
        2_100_000_000,
    ),
    ("Películas/Viaje a la Luna (1902).mp4", 240_000_000),
    ("Series/Caminandes/Caminandes.S01E01.1080p.mkv", 180_000_000),
    ("Series/Caminandes/Caminandes.S01E02.1080p.mkv", 210_000_000),
    ("Series/Caminandes/Caminandes.S01E03.1080p.mkv", 260_000_000),
    ("Vídeos/IMG_2041.mov", 88_000_000),
    (
        "Música/Nina Simone - Live at Montreux/01 Little Girl Blue.flac",
        41_000_000,
    ),
    (
        "Música/Nina Simone - Live at Montreux/02 Backlash Blues.flac",
        38_000_000,
    ),
    (
        "Música/Nina Simone - Live at Montreux/03 Be My Husband.flac",
        44_000_000,
    ),
    ("Música/Musopen - Goldberg/01 Aria.mp3", 6_100_000),
    ("Música/Musopen - Goldberg/02 Variatio 1.mp3", 4_300_000),
    ("Cómics/Pepper&Carrot/Pepper&Carrot #36.cbz", 39_000_000),
    ("Cómics/Pepper&Carrot/Pepper&Carrot #37.cbz", 44_000_000),
    ("Cómics/Pepper&Carrot/Pepper&Carrot #38.cbz", 42_000_000),
    ("Libros/Don Quijote de la Mancha.epub", 4_800_000),
    ("Libros/La Regenta.epub", 3_100_000),
    ("Libros/Niebla.epub", 1_200_000),
    ("Imágenes/Faros del Atlántico/faro-01.jpg", 6_400_000),
    ("Imágenes/Faros del Atlántico/faro-02.jpg", 6_100_000),
    ("Imágenes/Faros del Atlántico/faro-03.jpg", 5_900_000),
    ("Imágenes/Faros del Atlántico/faro-04.jpg", 7_300_000),
    ("Juegos/OpenTTD 14.1.dmg", 68_000_000),
    ("Programas/Blender 5.2.dmg", 410_000_000),
    ("Programas/Inkscape 1.6.dmg", 190_000_000),
    ("Modelos/Qwen4-35B-A3B-Q4_K_M.gguf", 21_200_000_000),
    ("Documentos/Informe anual del Banco Mundial.pdf", 18_600_000),
    ("Documentos/Constitución española.pdf", 1_100_000),
    ("Otros/recetas de la abuela.zip", 12_000_000),
    (
        "Películas/La pasión de Juana de Arco (1928).mkv",
        4_100_000_000,
    ),
    (
        "Películas/El gabinete del doctor Caligari (1920).mkv",
        2_700_000_000,
    ),
    ("Libros/Fortunata y Jacinta.epub", 5_300_000),
    ("Libros/Marianela.pdf", 900_000),
];

pub(super) fn elemento(id: i64, ruta: &str, tamano: u64) -> Elemento {
    Elemento {
        id,
        ruta: PathBuf::from(BASE).join(ruta),
        en_carpeta: true,
        tamano,
        modificado: id,
        // De lo último a lo de hace meses.
        anadido: AHORA - id * DIA * 3 / 2,
        inodo: id.unsigned_abs(),
        ..Elemento::default()
    }
}

/// Pone unos elementos, leídos como los lee la app.
pub(crate) fn poner(s: &mut State, elementos: Vec<Elemento>) {
    let raices = [PathBuf::from(BASE)];
    let mut fichas: Vec<Ficha> = elementos
        .into_iter()
        .map(|e| {
            let l = Lectura::de(&e.ruta, e.paquete, &raices);
            Ficha::nueva(e, l)
        })
        .collect();
    obras::unir(&mut fichas, &s.biblioteca.saber);
    s.biblioteca.general = Some(BASE.into());
    s.biblioteca.poner_fichas(Arc::new(fichas));
    s.pantalla = Pantalla::Biblioteca;
    s.foco = None;
    s.disco = Some((485_000_000_000, 994_000_000_000));
    s.preferencias.biblioteca.desplegada = true;
    con_portadas(s);
    biblioteca::poner_al_dia_ya(s);
}

/// Una marina inventada: hace de foto y de portada donde la app pondría la de verdad.
fn marina(i: usize) -> rune::Pixels {
    let (ancho, alto) = (240_u32, 320_u32);
    let mezcla = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
    let cielos = [
        ([22.0, 38.0, 84.0], [246.0, 166.0, 110.0]),
        ([96.0, 170.0, 214.0], [232.0, 240.0, 236.0]),
        ([58.0, 34.0, 78.0], [230.0, 110.0, 118.0]),
        ([28.0, 82.0, 104.0], [240.0, 214.0, 150.0]),
    ];
    let (arriba, abajo) = cielos[i % cielos.len()];
    let sol = [0.3 + 0.13 * (i % 4) as f32, 0.44];
    let mut puntos = Vec::with_capacity((ancho * alto * 4) as usize);
    for y in 0..alto {
        for x in 0..ancho {
            let (u, v) = (x as f32 / ancho as f32, y as f32 / alto as f32);
            let lejos = ((u - sol[0]).powi(2) + ((v - sol[1]) * 1.33).powi(2)).sqrt();
            let color = if v < 0.58 {
                let cielo = mezcla(arriba, abajo, v / 0.58);
                mezcla(
                    cielo,
                    [255.0, 244.0, 214.0],
                    (1.0 - (lejos - 0.09) * 60.0).clamp(0.0, 1.0),
                )
            } else {
                let ola = ((v * 90.0 + (u * 9.0 + i as f32).sin() * 1.6).sin() * 0.5 + 0.5) * 0.18;
                let brillo = (1.0 - (u - sol[0]).abs() * 5.0).max(0.0) * ola * 3.0;
                let mar = mezcla(arriba, [8.0, 30.0, 48.0], (v - 0.58) * 1.6 - ola);
                mezcla(mar, abajo, brillo.min(1.0))
            };
            puntos.extend(color.map(|c| c.clamp(0.0, 255.0) as u8));
            puntos.push(255);
        }
    }
    rune::Pixels::from_rgba(ancho, alto, puntos)
}

/// Dos descargas terminadas, y la imagen que ya tienen en la Biblioteca.
pub(super) fn imagenes_de_las_descargas(s: &mut State) {
    let suyas = ["a4", "a5"].into_iter().zip(1..).map(|(id, n)| Elemento {
        descarga: Some(id.to_owned()),
        ..elemento(n, &format!("Películas/{id}.mkv"), 1_000_000_000)
    });
    let suyas = suyas.collect();
    poner(s, suyas);
    s.pantalla = Pantalla::Descargas;
    let limpia = s.verificaciones["a4"].clone();
    s.verificaciones.insert("a5".into(), limpia);
    let fichas = Arc::clone(&s.biblioteca.fichas);
    for (i, f) in fichas.iter().enumerate() {
        s.biblioteca.miniaturas.poner_de_muestra(f, retrato(i));
    }
}

/// Alguien de medio cuerpo sobre un fondo liso. De una imagen sin nadie que se distinga no se saca dibujo.
fn retrato(i: usize) -> rune::Pixels {
    let (ancho, alto) = (320_u32, 240_u32);
    let fondo = [[236.0, 214.0, 170.0], [150.0, 196.0, 220.0]][i % 2];
    let ropa = [[150.0, 36.0, 44.0], [32.0, 48.0, 96.0]][i % 2];
    let mut puntos = Vec::with_capacity((ancho * alto * 4) as usize);
    for y in 0..alto {
        for x in 0..ancho {
            let (u, v) = (x as f32 / alto as f32 - 0.667, y as f32 / alto as f32);
            let dentro = |cu: f32, cv: f32, ru: f32, rv: f32| {
                ((u - cu) / ru).powi(2) + ((v - cv) / rv).powi(2) < 1.0
            };
            let luz = 1.0 - (u + 0.2).abs() * 0.35;
            let color: [f32; 3] = if dentro(0.0, 0.24, 0.17, 0.13) {
                [58.0, 36.0, 26.0]
            } else if dentro(0.0, 0.36, 0.14, 0.18) {
                [226.0, 176.0, 146.0]
            } else if dentro(0.0, 0.98, 0.36, 0.42) {
                ropa
            } else {
                fondo
            };
            puntos.extend(color.map(|c| (c * luz).clamp(0.0, 255.0) as u8));
            puntos.push(255);
        }
    }
    rune::Pixels::from_rgba(ancho, alto, puntos)
}

/// Las portadas que ya se han abierto: las de las fotos, los cómics y los PDF.
fn con_portadas(s: &mut State) {
    let fichas = Arc::clone(&s.biblioteca.fichas);
    let suyas = fichas.iter().filter(|f| {
        matches!(
            f.l.clase,
            biblioteca::Clase::Imagenes | biblioteca::Clase::Comics
        )
    });
    for (i, f) in suyas.take(24).enumerate() {
        s.biblioteca.miniaturas.poner_de_muestra(f, marina(i));
    }
}

fn las_de_siempre() -> Vec<Elemento> {
    let mut todas: Vec<Elemento> = OBRAS
        .iter()
        .zip(1..)
        .map(|((ruta, tamano), id)| elemento(id, ruta, *tamano))
        .collect();
    for i in [0, 13, 16] {
        todas[i].favorito = true;
    }
    todas[16].etiquetas = vec!["Pendiente".into(), "Clásicos".into()];
    todas
}

fn a_medias(s: &mut State, i: usize, parte: u32, de: u32) {
    let e = elemento(
        i64::try_from(i).unwrap_or_default() + 1,
        OBRAS[i].0,
        OBRAS[i].1,
    );
    let marca = Marca {
        parte,
        de,
        donde: String::new(),
    };
    let clave = visor::clave_de(&e.ruta, e.tamano, e.modificado);
    s.visor.marcas.insert(clave, marca);
}

pub(super) fn vacia(s: &mut State) {
    super::equipo(s);
    poner(s, Vec::new());
}

pub(super) fn leyendo(s: &mut State) {
    super::equipo(s);
    s.pantalla = Pantalla::Biblioteca;
}

pub(super) fn tres(s: &mut State) {
    super::equipo(s);
    poner(
        s,
        [0, 15, 16]
            .into_iter()
            .map(|i| {
                elemento(
                    i64::try_from(i).unwrap_or_default() + 1,
                    OBRAS[i].0,
                    OBRAS[i].1,
                )
            })
            .collect(),
    );
    s.preferencias.biblioteca.desplegada = false;
}

pub(super) fn rejilla(s: &mut State) {
    super::equipo(s);
    a_medias(s, 0, 77, 100);
    a_medias(s, 15, 30, 48);
    a_medias(s, 16, 31, 100);
    s.biblioteca.colecciones = vec![
        Coleccion {
            id: 1,
            nombre: "Para el viaje".into(),
            elementos: vec![1, 14, 17],
            regla: None,
        },
        Coleccion {
            id: 2,
            nombre: "Cine mudo".into(),
            elementos: vec![1, 2, 3, 4],
            regla: None,
        },
    ];
    poner(s, las_de_siempre());
}

/// Diez mil, para ver que la lista larga se ve igual y cuesta lo mismo.
pub(super) fn diez_mil(s: &mut State) {
    super::equipo(s);
    let muchas = (0..10_000_usize)
        .map(|i| {
            let id = i64::try_from(i).unwrap_or_default() + 1;
            let ruta = match i % 8 {
                0 => format!("Películas/Noticiario {:04} ({}).mkv", i / 8, 1900 + i % 60),
                1 => format!(
                    "Series/Crónicas/Crónicas.S{:02}E{:02}.mkv",
                    1 + i / 160,
                    1 + i / 8 % 20
                ),
                2 | 3 => format!(
                    "Música/Cuarteto {} - Obras/{:02} Pieza.flac",
                    i / 96,
                    1 + i / 8 % 12
                ),
                4 => format!(
                    "Cómics/Revista {}/Revista {} #{:02}.cbz",
                    i / 400,
                    i / 400,
                    1 + i / 8 % 50
                ),
                5 => format!("Libros/Tomo {i:05}.epub"),
                6 => format!("Imágenes/Álbum {}/foto-{i:05}.jpg", i / 320),
                _ => format!("Documentos/Acta {i:05}.pdf"),
            };
            let mut e = elemento(id, &ruta, 1_000_000 + (i as u64 * 7_919) % 900_000_000);
            e.anadido = AHORA - id * 3_600;
            e
        })
        .collect();
    poner(s, muchas);
}

pub(super) fn diez_mil_en_lista(s: &mut State) {
    diez_mil(s);
    s.preferencias.biblioteca.vista = Vista::Lista;
}

pub(super) fn lista(s: &mut State) {
    rejilla(s);
    s.preferencias.biblioteca.vista = Vista::Lista;
    elegir(s, &[0, 2, 3]);
}

pub(super) fn columnas(s: &mut State) {
    rejilla(s);
    s.preferencias.biblioteca.vista = Vista::Columnas;
    s.biblioteca.camino.clase = Some(Clase::Comics);
    s.biblioteca.camino.grupo = biblioteca::grupos_de(&s.biblioteca, Clase::Comics)
        .first()
        .map(|(g, _)| g.clave.clone());
    s.biblioteca.abierta = Some("e:16".into());
}

fn elegir(s: &mut State, cuales: &[usize]) {
    let claves: BTreeSet<String> = cuales
        .iter()
        .filter_map(|i| s.biblioteca.entradas.get(*i))
        .map(|e| e.clave.clone())
        .collect();
    s.biblioteca.elegidas = claves;
}

pub(super) fn con_ficha(s: &mut State) {
    rejilla(s);
    s.biblioteca.elegidas = BTreeSet::from(["e:16".to_owned()]);
    s.biblioteca.abierta = Some("e:16".into());
}

pub(super) fn ficha_de_grupo(s: &mut State) {
    rejilla(s);
    let disco = s
        .biblioteca
        .entradas
        .iter()
        .find(|e| e.clase == Clase::Musica)
        .map(|e| e.clave.clone());
    s.biblioteca.elegidas = disco.clone().into_iter().collect();
    s.biblioteca.abierta = disco;
}

/// Una elegida, y la ficha cerrada: lo que se puede hacer con ella va en la barra.
pub(super) fn una(s: &mut State) {
    rejilla(s);
    s.preferencias.biblioteca.sin_ficha = true;
    elegir(s, &[1]);
}

pub(super) fn elegidas(s: &mut State) {
    rejilla(s);
    elegir(s, &[0, 1, 3]);
}

/// Cada pega: un disco que no está, iCloud, uno que falta, sin garantías y solo lectura.
pub(super) fn con_pegas(s: &mut State) {
    super::equipo(s);
    let mut todas: Vec<Elemento> = las_de_siempre().into_iter().take(24).collect();
    todas.retain(|e| ![5, 6, 7].contains(&e.id));
    todas[0].ruta = PathBuf::from("/Volumes/Cine/Metropolis (1927).mkv");
    s.biblioteca.carpetas = vec![("/Volumes/Cine".into(), Some("Cine".into()))];
    todas[1].en_nube = true;
    todas[2].falta = true;
    todas[3].bajado = true;
    todas[3].acceso = biblioteca::SIN_GARANTIAS;
    todas[4].solo_lectura = true;
    poner(s, todas);
    s.biblioteca.elegidas = BTreeSet::from(["e:1".to_owned()]);
    s.biblioteca.abierta = Some("e:1".into());
}

/// La carpeta que se buscaba parece la elegida, pero no lo tiene todo.
pub(super) fn falta_algo(s: &mut State) {
    con_pegas(s);
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Faltan {
        vieja: "/Volumes/Cine".into(),
        hay: undaload_engines::manager::Parecido {
            carpeta: "/Volumes/Películas".into(),
            estan: 211,
            faltan: 3,
        },
    }));
}

pub(super) fn sin_favoritos(s: &mut State) {
    tres(s);
    s.biblioteca.sitio = Sitio::Favoritos;
    s.biblioteca.sucia = true;
    biblioteca::poner_al_dia(s);
}

pub(super) fn nada_buscado(s: &mut State) {
    rejilla(s);
    s.biblioteca.buscar = TextEdit::new("zarzuela");
    s.biblioteca.sucia = true;
    biblioteca::poner_al_dia(s);
}

pub(super) fn papelera(s: &mut State) {
    rejilla(s);
    s.biblioteca.sitio = Sitio::Papelera;
    s.biblioteca.papelera = [(2_usize, 1_i64), (12, 2), (29, 3)]
        .into_iter()
        .map(|(i, apunte)| Papelera {
            apunte,
            cuando: AHORA - apunte * DIA,
            de: PathBuf::from(BASE).join(OBRAS[i].0),
            a: PathBuf::from("/yo/.Trash").join(OBRAS[i].0.rsplit('/').next().unwrap_or_default()),
            tamano: OBRAS[i].1,
        })
        .collect();
}

/// No se ha podido leer el diario, y no se sabía nada.
pub(super) fn papelera_sin_leer(s: &mut State) {
    papelera_de_antes(s);
    s.biblioteca.papelera.clear();
}

/// No se ha podido volver a leer: lo de antes sigue a la vista.
pub(super) fn papelera_de_antes(s: &mut State) {
    papelera(s);
    let motivo = "no se pudo leer o guardar la lista de descargas".to_owned();
    let vez = s.biblioteca.papelera_vez;
    biblioteca::recibir(s, biblioteca::Noticia::Papelera(vez, Err(motivo)));
}

/// macOS no vigila una carpeta, y tampoco se deja mirar.
pub(super) fn sin_mirar(s: &mut State) {
    rejilla(s);
    let motivo = "sin permiso para acceder al archivo o la carpeta".to_owned();
    s.biblioteca.sin_mirar = Some((PathBuf::from("/Volumes/Cine/Películas"), motivo));
}

pub(super) fn espacio(s: &mut State) {
    super::equipo(s);
    let mut todas = las_de_siempre();
    todas.push(elemento(90, "Películas/Metropolis copia.mkv", OBRAS[0].1));
    todas.push(elemento(91, "Otros/viejo/Don Quijote.epub", OBRAS[16].1));
    todas.push(elemento(92, "Otros/Don Quijote (1).epub", OBRAS[16].1));
    poner(s, todas);
    s.biblioteca.sitio = Sitio::Espacio;
    let copia = |id: i64, familia: u64, suyo: u64| Copia { id, familia, suyo };
    s.biblioteca.repetidos.paso = Paso::Listo(vec![
        Iguales {
            tamano: OBRAS[0].1,
            elementos: vec![copia(1, 1, OBRAS[0].1), copia(90, 90, OBRAS[0].1)],
        },
        Iguales {
            tamano: OBRAS[16].1,
            elementos: vec![copia(17, 17, 0), copia(91, 17, 0), copia(92, 17, 0)],
        },
    ]);
}

pub(super) fn ordenar(s: &mut State) {
    rejilla(s);
    let p = Propuesta::de_muestra;
    let plan = organizar::de_muestra(vec![
        p(
            "Metropolis.1927.2160p.BluRay.x265-GRUPO.mkv",
            "Películas/Metropolis (1927).mkv",
            false,
        ),
        p(
            "Caminandes.S01E02.1080p.WEB.mkv",
            "Series/Caminandes/Temporada 1/Caminandes - S01E02.mkv",
            false,
        ),
        p(
            "PC_ep38_es.cbz",
            "Cómics/Pepper&Carrot/Pepper&Carrot #38.cbz",
            false,
        ),
        p(
            "nina_montreux",
            "Música/Nina Simone/Live at Montreux",
            false,
        ),
        p(
            "quijote_v2_final.epub",
            "Libros/Miguel de Cervantes/Don Quijote de la Mancha.epub",
            true,
        ),
        p(
            "Qwen4-35B-A3B-Q4_K_M.gguf",
            "Modelos/Qwen4-35B-A3B-Q4_K_M.gguf",
            false,
        ),
        p(
            "Informe anual del Banco Mundial.pdf",
            "Documentos/Informe anual del Banco Mundial.pdf",
            false,
        ),
    ]);
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Organizar(Box::new(plan))));
}

pub(super) fn a_coleccion(s: &mut State) {
    rejilla(s);
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::ACual {
        ids: vec![1, 2],
        nueva: TextEdit::new(""),
    }));
}

pub(super) fn etiquetas(s: &mut State) {
    rejilla(s);
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Etiquetas {
        ids: vec![17],
        puestas: BTreeSet::from(["Pendiente".to_owned()]),
        nueva: TextEdit::new(""),
    }));
}

pub(super) fn traer(s: &mut State) {
    rejilla(s);
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Traer {
        rutas: vec!["/yo/Películas de papá".into()],
        carpetas: true,
    }));
}

/// Una película soltada en la ventana.
pub(super) fn soltado(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Soltado {
        rutas: vec!["/yo/Metrópolis (1927).mkv".into()],
        abrir: Some(crate::visor::Con::Visor),
        guardar: true,
        compartir: true,
        juego: None,
    }));
}

/// La carpeta de un juego de los que abre `ScummVM`: donde otras cosas dicen «Abrir», dice «Jugar».
pub(super) fn soltado_juego(s: &mut State) {
    soltado(s);
    let suya = std::path::PathBuf::from("/yo/El faro sumergido");
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Soltado {
        rutas: vec![suya.clone()],
        abrir: None,
        guardar: true,
        compartir: true,
        juego: Some(suya),
    }));
}

/// Varias cosas a la vez: no se abren ni se comparten juntas.
pub(super) fn soltado_varios(s: &mut State) {
    soltado(s);
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Soltado {
        rutas: [
            "uno.pdf",
            "Fotos de la excursión a la laguna.zip",
            "tres.epub",
            "cuatro.cbz",
        ]
        .map(|n| std::path::Path::new("/yo").join(n))
        .to_vec(),
        abrir: None,
        guardar: true,
        compartir: false,
        juego: None,
    }));
}

pub(super) fn vaciar(s: &mut State) {
    papelera(s);
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Vaciar {
        apuntes: vec![1, 2, 3],
        bytes: 2_116_000_000,
    }));
}

pub(super) fn renombrar(s: &mut State) {
    rejilla(s);
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Nombre {
        id: 1,
        texto: TextEdit::new("Metropolis.1927.2160p.BluRay"),
        fallo: None,
    }));
}

/// Tras comprobar unos cuantos: tres no están enteros.
pub(super) fn rotos(s: &mut State) {
    use crate::biblioteca::enteros::{Arreglo, Roto};
    diez_mil(s);
    let roto = |cual: &str, que_le_pasa: &str, arreglo| Roto {
        ruta: format!("{BASE}/{cual}").into(),
        cual: format!("«{cual}»"),
        que_le_pasa: que_le_pasa.into(),
        arreglo,
    };
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Rotos {
        rotos: vec![
            roto(
                "Metropolis",
                "se acaba antes de tiempo: en 1:05:12 de 2:33:04",
                Some(Arreglo::Video),
            ),
            roto(
                "Partituras del coro",
                "está dañado o incompleto, o no es lo que dice su nombre",
                Some(Arreglo::Comprimido),
            ),
            roto("Plano de la casa de la abuela", "le falta el final", None),
        ],
        bien: 38,
        sin_saber: "De 4 no se puede saber".into(),
    }));
}

/// Los capítulos de una serie, con un nombre para todos.
pub(super) fn renombrar_varios(s: &mut State) {
    super::obras::serie(s);
    let ids: Vec<i64> = s.biblioteca.fichas.iter().map(|f| f.e.id).take(8).collect();
    acciones::hacer(
        s,
        &ids,
        crate::descarga::Que::Nombre,
        &mut rune::Tx::default(),
    );
}

/// Con ese dos se llamarían igual.
pub(super) fn renombrar_mal(s: &mut State) {
    renombrar_varios(s);
    if let Some(Dialogo::Biblioteca(Cuadro::Nombres { patron, .. })) = &mut s.dialogo {
        *patron = TextEdit::new("Caminandes");
    }
}

pub(super) fn deshacer(s: &mut State) {
    papelera(s);
    rejilla(s);
    biblioteca::ir(s, Sitio::Todo);
    acciones::apilar(
        s,
        acciones::Vuelta::Diario {
            apunte: 1,
            titulo: "Mover 3 archivos a la Papelera".to_owned(),
        },
    );
    s.avisar_con_vuelta("3 archivos en la Papelera", String::new());
}

/// Las fotos una a una y por meses, según la cámara.
pub(super) fn por_meses(s: &mut State) {
    /// El 14 de agosto de 2026, y un día en segundos.
    const DE: i64 = 1_786_665_600;
    const DIA: i64 = 86_400;
    super::equipo(s);
    let dias = [0, 0, 1, 3, 20, 21, 21, 48, 50, 51, 95, 96];
    let todas = (1..).zip(dias).map(|(id, dias)| {
        let mut e = elemento(
            id,
            &format!("Imágenes/Verano/IMG_{:04}.jpg", 2_040 + id),
            4_200_000,
        );
        e.modificado = DE - dias * DIA;
        e
    });
    poner(s, todas.collect());
    con_portadas(s);
    s.preferencias.biblioteca.orden = biblioteca::Orden::Fecha;
    biblioteca::ir(s, Sitio::Clase(Clase::Imagenes));
}

/// Lo buscado sale por dentro de tres: el título de dos no lo dice.
pub(super) fn por_dentro(s: &mut State) {
    por_dentro_al_pie(s);
    s.biblioteca.textos.viendo = true;
}

/// Una película recién bajada: una tarjeta y, en su ficha, lo que traía.
pub(super) fn tambien_venia(s: &mut State) {
    use crate::biblioteca::junto::{self, Suelto};
    super::equipo(s);
    let mut todas = las_de_siempre();
    let carpeta = format!("{BASE}/Películas/Sintel.2010.1080p.WEB.H264-CLASSiCALHD");
    let mut suya = todas[0].clone();
    suya.id = todas.iter().map(|e| e.id).max().unwrap_or_default() + 1;
    suya.ruta = format!("{carpeta}/Sintel.2010.1080p.WEB.H264.mkv").into();
    suya.anadido += 60;
    (suya.tamano, suya.bajado) = (577_000_000, true);
    let id = suya.id;
    todas.push(suya);
    poner(s, todas);
    let b = &mut s.biblioteca;
    b.abierta = b
        .entradas
        .iter()
        .find(|e| e.ids.contains(&id))
        .map(|e| e.clave.clone());
    let traia = [
        ("Trailers/sintel.2010.trailer.mkv", 42_300_000),
        ("Deleted Scenes/final.alternativo.mkv", 18_700_000),
        ("Sample/sintel.2010.sample.mkv", 21_400_000),
        ("Extras/making.of.mkv", 118_000_000),
        ("Screens/01.png", 1_900_000),
        ("Screens/02.png", 2_100_000),
        ("Sintel.2010.1080p.WEB.H264.es.srt", 31_000),
        ("Sintel.2010.1080p.WEB.H264.nfo", 4_200),
        ("Torrent Downloaded From UIndex.org.txt", 129),
    ];
    let hay = traia.map(|(nombre, tamano)| Suelto {
        ruta: format!("{carpeta}/{nombre}").into(),
        tamano,
    });
    junto::poner_en_la_abierta(b, hay.into());
}

/// Uno se llama así y, al pie, dentro de cuántos más sale.
pub(super) fn por_dentro_al_pie(s: &mut State) {
    use undaload_engines::textos::{ABRE, CIERRA, Hallado};
    super::equipo(s);
    poner(s, las_de_siempre());
    s.biblioteca.buscar = rune::TextEdit::new("mancha");
    biblioteca::buscado(s);
    let de = |archivo: &str, sitio, veces, frase: &str| {
        let suyo = |f: &&Arc<Ficha>| f.e.ruta.ends_with(archivo);
        let f = s.biblioteca.fichas.iter().find(suyo)?;
        Some(Hallado {
            elemento: f.e.id,
            sitio,
            fragmento: frase
                .replace('[', &ABRE.to_string())
                .replace(']', &CIERRA.to_string()),
            veces,
        })
    };
    let hallados = [
        de(
            "Don Quijote de la Mancha.epub",
            1,
            212,
            "En un lugar de la [Mancha], de cuyo nombre no quiero acordarme, no ha mucho tiempo que vivía un hidalgo…",
        ),
        de(
            "Constitución española.pdf",
            41,
            1,
            "…las provincias limítrofes con características comunes, entre ellas las de La [Mancha], podrán acceder…",
        ),
        de(
            "Marianela.pdf",
            87,
            3,
            "…y la [mancha] oscura de los castaños se fue tragando el camino hasta que no quedó más que la voz…",
        ),
    ];
    s.biblioteca.textos.hallados = hallados.into_iter().flatten().collect();
}

/// Todo desplegado y diez colecciones: en el lateral no caben, y las secciones siguen a la vista.
pub(super) fn llena(s: &mut State) {
    super::equipo(s);
    let mut todas = las_de_siempre();
    todas[7].adulto = Some(true);
    poner(s, todas);
    s.biblioteca.colecciones = [
        "Para el viaje",
        "Cine mudo",
        "Clásicos",
        "Para leer en verano",
        "Domingos",
        "Con los niños",
        "Trabajo",
        "Fotos de faros",
        "Para regalar",
        "Pendiente de ordenar",
    ]
    .iter()
    .zip(1..)
    .map(|(nombre, id)| Coleccion {
        id,
        nombre: (*nombre).to_owned(),
        elementos: vec![id, id + 1],
        regla: None,
    })
    .collect();
}

/// La misma, sabiendo lo que dura cada película, para elegir una.
pub(super) fn para_ver(s: &mut State) {
    use crate::biblioteca::obras::Averiguada;
    use undaload_sources::fichas::detalle::Detalle;
    llena(s);
    let clave = |ruta: &str| {
        let fichas = s.biblioteca.fichas.iter();
        let mut suyas = fichas.filter(|f| f.e.ruta.to_string_lossy().contains(ruta));
        suyas.find_map(|f| f.obra.as_ref().map(|o| o.clave.clone()))
    };
    let duran = [
        ("Metropolis", 153),
        ("Nosferatu", 94),
        ("maquinista", 79),
        ("Luna", 13),
    ];
    let duran = duran.map(|(ruta, minutos)| (clave(ruta), minutos));
    let saber = std::sync::Arc::make_mut(&mut s.biblioteca.saber);
    for (clave, minutos) in duran {
        let d = Detalle {
            minutos: Some(minutos),
            ..Detalle::default()
        };
        let suya = Averiguada::Una(std::sync::Arc::new(d));
        saber.averiguadas.extend(clave.map(|clave| (clave, suya)));
    }
}

/// Tres que su título no delataba acaban de ir a Adultos.
pub(super) fn llevados(s: &mut State) {
    super::equipo(s);
    let mut todas = las_de_siempre();
    todas.extend(privados(3));
    poner(s, todas);
    crate::biblioteca::parecidos::avisar(s, &[100, 101, 102]);
}

/// La sección de adultos: lo que se ha dicho que lo es y nada más.
pub(super) fn adultos(s: &mut State) {
    super::equipo(s);
    let mut todas = las_de_siempre();
    for (i, id) in [100, 101].into_iter().enumerate() {
        let mut e = elemento(
            id,
            &format!("Vídeos/Vídeo privado {}.mp4", i + 1),
            900_000_000,
        );
        e.adulto = Some(true);
        todas.push(e);
    }
    poner(s, todas);
    biblioteca::ir(s, Sitio::Adultos);
    biblioteca::poner_al_dia(s);
}

/// Lo mismo, elegido que vaya con todo lo demás.
pub(super) fn con_adultos(s: &mut State) {
    adultos(s);
    crate::adultos::elegir(s, crate::adultos::Adultos::ConLoDemas);
    biblioteca::ir(s, Sitio::Todo);
    biblioteca::poner_al_dia(s);
}

fn privados(cuantos: i64) -> Vec<Elemento> {
    (0..cuantos)
        .map(|i| {
            let ruta = format!("Vídeos/Vídeo privado {}.mp4", i + 1);
            let mut e = elemento(100 + i, &ruta, 900_000_000);
            e.adulto = Some(true);
            e
        })
        .collect()
}

/// Tres descargas, y las tres en su sección: no puede parecer que no hay nada.
pub(super) fn todo_aparte(s: &mut State) {
    super::equipo(s);
    poner(s, privados(3));
}

/// Con cosas a la vista, y otras que no salen con ellas.
pub(super) fn algo_aparte(s: &mut State) {
    super::equipo(s);
    let mut todas = las_de_siempre();
    todas.extend(privados(3));
    poner(s, todas);
    s.biblioteca.papelera = vec![Papelera {
        apunte: 1,
        de: PathBuf::from(BASE).join("Vídeos/Prueba.mov"),
        a: PathBuf::from("/yo/.Trash/Prueba.mov"),
        cuando: AHORA,
        tamano: 88_000_000,
    }];
    s.biblioteca
        .sin_ficha
        .insert(Aparte::OtroDisco("Cine".into()), 4);
}

pub(super) fn algo_aparte_en_lista(s: &mut State) {
    algo_aparte(s);
    s.preferencias.biblioteca.vista = Vista::Lista;
}

pub(super) fn algo_aparte_en_columnas(s: &mut State) {
    algo_aparte(s);
    s.preferencias.biblioteca.vista = Vista::Columnas;
}

/// Sus carpetas en Ajustes: una a la vista y otra en un disco que no está.
pub(super) fn en_ajustes(s: &mut State) {
    super::equipo(s);
    poner(s, las_de_siempre());
    s.biblioteca.carpetas = vec![
        (PathBuf::from("/yo/Fotos de siempre"), None),
        (
            PathBuf::from("/Volumes/Cine/Películas"),
            Some("Cine".into()),
        ),
    ];
    s.pantalla = Pantalla::Ajustes;
}

const SALON: &str = "5e1f0c0de5e1f0c0de5e1f0c0de00001";

fn salon(como: servidores::Como) -> servidores::Suyo {
    servidores::Suyo {
        de: Servidor {
            id: SALON.into(),
            nombre: "Salón".into(),
            direccion: "http://192.168.1.20:8096".into(),
            usuario_nombre: "Ana".into(),
            ..Servidor::default()
        },
        como,
        cosas: 214,
        certificado: None,
    }
}

fn certificado(pega: Pega) -> Certificado {
    Certificado {
        donde: "nas.local:8920".into(),
        huella: "3fa91c0e7b52d8846ef01a9c5d3b27e4906cb1f8a2d47e53018fbc6de92a7510".into(),
        pega,
    }
}

/// Uno que se ha hecho su certificado.
pub(super) fn servidor_por_confiar(s: &mut State) {
    rejilla(s);
    let mut e = servidores::Entrada::nueva("https://nas.local:8920", "ana")
        .con_certificado(certificado(Pega::Desconocido));
    e.contrasena = TextEdit::new("secreta").secure();
    e.hallados = Some(Vec::new());
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Servidor(Box::new(e))));
}

/// Ya no enseña el que se dio por bueno.
pub(super) fn otro_certificado(s: &mut State) {
    rejilla(s);
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Certificado {
        servidor: SALON.into(),
        cual: certificado(Pega::HaCambiado),
    }));
}

/// Uno con el certificado dado por bueno y otro que enseña uno distinto.
pub(super) fn ajustes_certificados(s: &mut State) {
    ajustes_servidores(s);
    s.servidores.suyos.truncate(2);
    s.servidores.suyos[0].de.huella = Some(certificado(Pega::Desconocido).huella);
    let otro = &mut s.servidores.suyos[1];
    otro.de.huella = Some("00".repeat(32));
    otro.como = servidores::Como::Certificado;
    otro.certificado = Some(certificado(Pega::HaCambiado));
}

/// Lo de un servidor de casa, junto a lo de siempre.
pub(super) fn con_servidor(s: &mut State) {
    s.servidores.suyos = vec![salon(servidores::Como::Listo)];
    let mut todas = las_de_siempre();
    let suyas = [
        ("Películas/Sintel (2010)/Sintel (2010).mkv", 1_900_000_000),
        (
            "Películas/Tears of Steel (2012)/Tears of Steel (2012).mkv",
            6_300_000_000,
        ),
        (
            "Series/Pioneer One/Temporada 01/Pioneer One - S01E01.mkv",
            700_000_000,
        ),
        (
            "Series/Pioneer One/Temporada 01/Pioneer One - S01E02.mkv",
            690_000_000,
        ),
    ];
    for (i, (ruta, tamano)) in suyas.into_iter().enumerate() {
        let mut e = elemento(-(i as i64) - 1, ruta, tamano);
        e.ruta = PathBuf::from(format!("/.undaload-servidores/{SALON}")).join(ruta);
        e.anadido = AHORA - i as i64 * 3_600;
        e.solo_lectura = true;
        todas.push(e);
    }
    poner(s, todas);
}

pub(super) fn ficha_de_servidor(s: &mut State) {
    con_servidor(s);
    s.biblioteca.abierta = Some("e:-1".to_owned());
}

fn hallado(id: &str, nombre: &str, direccion: &str, tipo: Tipo) -> Hallado {
    Hallado {
        id: id.into(),
        nombre: nombre.into(),
        direccion: direccion.into(),
        tipo,
    }
}

/// Han contestado dos.
pub(super) fn anadir_servidor(s: &mut State) {
    rejilla(s);
    let mut e = servidores::Entrada::nueva("http://192.168.1.20:8096", "ana");
    e.hallados = Some(vec![
        hallado("a1", "Salón", "http://192.168.1.20:8096", Tipo::Jellyfin),
        hallado(
            "b2",
            "El servidor de películas del trastero de arriba",
            "http://192.168.1.31:8096",
            Tipo::Emby,
        ),
    ]);
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Servidor(Box::new(e))));
}

pub(super) fn buscar_servidor(s: &mut State) {
    rejilla(s);
    let e = servidores::Entrada::nueva("", "");
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Servidor(Box::new(e))));
}

pub(super) fn servidor_no_entra(s: &mut State) {
    rejilla(s);
    let mut e = servidores::Entrada::nueva("nas.local", "ana");
    e.hallados = Some(Vec::new());
    e.fallo = Some("El usuario o la contraseña no son esos".into());
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Servidor(Box::new(e))));
}

/// Uno que va bien, uno apagado y otro que pide volver a entrar.
/// Las teles pueden entrar, y con qué nombre sale en ellas.
pub(super) fn ajustes_teles(s: &mut State) {
    super::ajustes(s);
    s.selectores.filtro = rune::TextEdit::new("dlna");
    s.casa.recuerdo.teles = true;
    s.casa.teles = undaload_casa::teles::Foto {
        estado: undaload_casa::teles::Estado::Encendida,
        redes: vec!["casa".to_owned()],
        nombre: "Undaload (Mac Studio)".to_owned(),
    };
    let nombre = t!("Entrar desde la tele").to_owned();
    s.selectores.explicados.insert(nombre);
}

/// Encendido en casa, y ahora en la red de otro.
pub(super) fn ajustes_teles_en_otra_red(s: &mut State) {
    ajustes_teles(s);
    s.selectores.explicados.clear();
    s.casa.teles.estado = undaload_casa::teles::Estado::OtraRed;
}

pub(super) fn ajustes_servidores(s: &mut State) {
    rejilla(s);
    // Cada uno con el suyo: por él se sabe de cuál es el botón que se pulsa.
    let otro = |id: &str, nombre: &str, tipo, como| {
        let mut suyo = salon(como);
        suyo.de.id = id.into();
        suyo.de.nombre = nombre.into();
        suyo.de.tipo = tipo;
        suyo
    };
    s.servidores.suyos = vec![
        salon(servidores::Como::Listo),
        otro(
            "5e1f0c0de5e1f0c0de5e1f0c0de00002",
            "Trastero",
            Tipo::Emby,
            servidores::Como::NoContesta,
        ),
        otro(
            "5e1f0c0de5e1f0c0de5e1f0c0de00003",
            "Casa de la playa",
            Tipo::Jellyfin,
            servidores::Como::SinPermiso,
        ),
    ];
    s.pantalla = Pantalla::Ajustes;
    s.selectores.filtro = TextEdit::new("servidor");
}
