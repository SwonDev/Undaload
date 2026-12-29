//! El taller de verdad: el proceso aparte, encerrado, con muestras de cada formato y con archivos hechos para
//! romperlo.
//!
//! Este mismo programa hace de taller cuando lo arrancan con su argumento, así que no usa el armazón de
//! siempre. Se puede pedir una prueba suelta: `cargo test -p undaload-taller --test taller -- hostil`.

use undaload_encierro as _;

mod hostiles;

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use undaload_taller::{
    CampoPdf, Clase, ClaseCampo, Documento, Fallo, Formato, Guardar, Lamina, Lanzador, Limites,
    Pintar, Rellenos, Retoque, Sentido, Taller, Urgencia,
};

fn main() {
    if let Some(codigo) = undaload_taller::atender() {
        std::process::exit(codigo);
    }
    let pruebas: &[(&str, fn())] = &[
        ("cada_formato_se_ve", cada_formato_se_ve),
        ("de_pie_y_con_sus_datos", de_pie_y_con_sus_datos),
        ("el_color_no_se_apaga", el_color_no_se_apaga),
        ("lo_que_se_mueve", lo_que_se_mueve),
        ("un_trozo_de_cerca", un_trozo_de_cerca),
        (
            "retocada_se_guarda_como_se_ve",
            retocada_se_guarda_como_se_ve,
        ),
        ("comics_de_cada_clase", comics_de_cada_clase),
        ("rar_de_verdad", rar_de_verdad),
        (
            "los_nombres_de_un_zip_antiguo_se_leen",
            los_nombres_de_un_zip_antiguo_se_leen,
        ),
        (
            "se_leen_las_notas_que_trae_un_pdf",
            se_leen_las_notas_que_trae_un_pdf,
        ),
        (
            "se_leen_los_numeros_impresos_de_un_pdf",
            se_leen_los_numeros_impresos_de_un_pdf,
        ),
        ("se_sabe_si_un_pdf_va_firmado", se_sabe_si_un_pdf_va_firmado),
        (
            "un_formulario_se_rellena_en_una_copia",
            un_formulario_se_rellena_en_una_copia,
        ),
        (
            "por_llamarse_raw_no_deja_de_verse",
            por_llamarse_raw_no_deja_de_verse,
        ),
        ("copias_en_cada_formato", copias_en_cada_formato),
        ("esta_encerrado", esta_encerrado),
        ("lo_cancelado_no_se_hace", lo_cancelado_no_se_hace),
        ("si_se_cae_sigue", si_se_cae_sigue),
        ("si_no_es_un_taller_lo_dice", si_no_es_un_taller_lo_dice),
        ("hostil_bombas", hostil_bombas),
        ("hostil_medidas_falsas", hostil_medidas_falsas),
        ("hostil_enlaces_de_fuera", hostil_enlaces_de_fuera),
        (
            "hostil_nadie_lee_ni_llama_fuera",
            hostil_nadie_lee_ni_llama_fuera,
        ),
        ("hostil_cortados_y_revueltos", hostil_cortados_y_revueltos),
        ("hostil_memoria_y_tiempo", hostil_memoria_y_tiempo),
        ("hostil_ninguno_cuelga", hostil_ninguno_cuelga),
        ("hostil_los_que_se_portan_mal", hostil_los_que_se_portan_mal),
        ("musica_se_lee_y_se_etiqueta", musica_se_lee_y_se_etiqueta),
        ("hostil_musica", hostil_musica),
        ("rapidez", rapidez),
    ];
    let pedidas: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect();
    let mut van = 0;
    for (nombre, prueba) in pruebas {
        if pedidas.is_empty() || pedidas.iter().any(|p| nombre.contains(p.as_str())) {
            let empieza = Instant::now();
            prueba();
            println!("test {nombre} ... ok ({:.2?})", empieza.elapsed());
            van += 1;
        }
    }
    println!("\ntest result: ok. {van} passed; 0 failed");
}

fn taller() -> Taller {
    con(Limites::default())
}

fn con(limites: Limites) -> Taller {
    Taller::nuevo(Lanzador::este().expect("este programa"), limites)
}

fn muestra(nombre: &str) -> File {
    let ruta = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/muestras")
        .join(nombre);
    File::open(&ruta).unwrap_or_else(|e| panic!("{}: {e}", ruta.display()))
}

fn cancion(nombre: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../undaload-etiquetas/tests/muestras")
        .join(nombre)
}

fn musica_se_lee_y_se_etiqueta() {
    let taller = taller();
    let abrir = |ruta: &Path| taller.abrir(File::open(ruta).expect("muestra"));
    for (nombre, formato) in [("a.mp3", "MP3"), ("a.flac", "FLAC"), ("a.m4a", "AAC")] {
        let doc = abrir(&cancion(nombre));
        let e = doc.cancion(Urgencia::Ya).esperar().expect(nombre);
        assert_eq!(
            (e.titulo.as_deref(), e.formato.as_str()),
            (Some("Tono ñ"), formato)
        );
        let lamina = doc.caratula(96, Urgencia::Ya).esperar().expect("carátula");
        assert_eq!(lamina.mide(), (96, 96), "{nombre}");
    }
    let sin_nada = abrir(&cancion("a.wav"))
        .caratula(96, Urgencia::Ya)
        .esperar();
    assert_eq!(sin_nada.err(), Some(Fallo::NoEsta));

    let carpeta = Carpeta::nueva("musica");
    let copia = carpeta.0.join("copia.flac");
    std::fs::copy(cancion("a.flac"), &copia).expect("copia");
    let doc = abrir(&cancion("a.flac"));
    let cambios = undaload_etiquetas::Cambios {
        titulo: Some("Cambiado".into()),
        ..Default::default()
    };
    let abierta = File::options()
        .read(true)
        .write(true)
        .open(&copia)
        .expect("dos permisos");
    let e = doc
        .etiquetar(cambios, abierta)
        .esperar()
        .expect("se escribe");
    assert_eq!(e.titulo.as_deref(), Some("Cambiado"));
    let otra_vez = abrir(&copia)
        .cancion(Urgencia::Ya)
        .esperar()
        .expect("se lee");
    assert_eq!((otra_vez, e.con_caratula), (e, true));
}

/// Cortadas por todas partes y con los bytes cambiados: falla cada una, y las buenas se siguen leyendo.
fn hostil_musica() {
    let taller = taller();
    let carpeta = Carpeta::nueva("musica-rota");
    for nombre in ["a.mp3", "a.flac", "a.m4a", "a.ogg", "a.wv"] {
        let bytes = std::fs::read(cancion(nombre)).expect("muestra");
        for vuelta in 1..12_usize {
            let mut rota = bytes[..bytes.len() * vuelta / 12].to_vec();
            for i in (vuelta * 7..rota.len().min(2_000)).step_by(61) {
                rota[i] = 0xff;
            }
            let ruta = carpeta.0.join(format!("{vuelta}-{nombre}"));
            std::fs::write(&ruta, rota).expect("rota");
            let doc = taller.abrir(File::open(&ruta).expect("rota"));
            let _ = doc.cancion(Urgencia::Ya).esperar();
            let _ = doc.caratula(64, Urgencia::Ya).esperar();
        }
    }
    let buena = taller.abrir(File::open(cancion("a.mp3")).expect("buena"));
    assert!(buena.cancion(Urgencia::Ya).esperar().is_ok());
}

/// Una carpeta que se va al acabar.
struct Carpeta(PathBuf);

impl Carpeta {
    fn nueva(nombre: &str) -> Self {
        let ruta =
            std::env::temp_dir().join(format!("undaload-taller-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ruta);
        std::fs::create_dir_all(&ruta).expect("carpeta");
        Self(ruta)
    }

    fn con(&self, nombre: &str, bytes: &[u8]) -> File {
        let ruta = self.0.join(nombre);
        std::fs::write(&ruta, bytes).expect("se escribe");
        File::open(ruta).expect("se abre")
    }
}

impl Drop for Carpeta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pinta(doc: &Documento, pagina: u32, ancho: u32, alto: u32) -> Result<Lamina, Fallo> {
    doc.pintar(Pintar::entera(pagina, ancho, alto), Urgencia::Ya)
        .esperar()
}

/// La primera página de un cómic, que no es lo primero que trae.
fn una_pagina(doc: &Documento) -> u32 {
    let indice = doc.indice().esperar().expect("índice");
    let es = |n: &str| n.ends_with(".jpg");
    let e = indice.entradas.iter().find(|e| es(&e.nombre));
    e.expect("una página").numero
}

fn punto(l: &Lamina, x: u32, y: u32) -> [u8; 4] {
    let puntos = l.rgba().expect("se lee");
    let i = ((y * l.mide().0 + x) * 4) as usize;
    puntos[i..i + 4].try_into().expect("cuatro")
}

fn cerca(a: [u8; 4], b: [u8; 4], margen: i32) -> bool {
    a.iter()
        .zip(b)
        .all(|(a, b)| (i32::from(*a) - i32::from(b)).abs() <= margen)
}

/// Los colores de `foto`, que es sRGB, tal como quedan en Display P3.
const ROJO: [u8; 4] = [211, 52, 45, 255];
const AZUL: [u8; 4] = [53, 89, 194, 255];

fn cada_formato_se_ve() {
    let taller = taller();
    for (nombre, margen) in [
        ("foto.png", 3),
        ("foto.jpg", 8),
        ("foto.webp", 10),
        ("foto.avif", 10),
        ("foto.heic", 12),
        ("foto.jxl", 8),
        ("foto.bmp", 3),
        ("foto.tiff", 3),
        ("foto.psd", 3),
    ] {
        let doc = taller.abrir(muestra(nombre));
        let indice = doc.indice().esperar().expect(nombre);
        assert_eq!(
            (indice.clase, indice.paginas),
            (Clase::Imagen, 1),
            "{nombre}"
        );
        let mide = doc.medidas(vec![0], Urgencia::Ya).esperar().expect(nombre)[0].expect(nombre);
        assert_eq!((mide.ancho, mide.alto), (160.0, 120.0), "{nombre}");
        let l = pinta(&doc, 0, 80, 60).unwrap_or_else(|e| panic!("{nombre}: {e}"));
        assert_eq!(l.mide(), (80, 60));
        let (rojo, azul) = (punto(&l, 10, 10), punto(&l, 10, 50));
        assert!(cerca(rojo, ROJO, margen), "{nombre}: {rojo:?}");
        assert!(cerca(azul, AZUL, margen), "{nombre}: {azul:?}");
    }
    let pdf = taller.abrir(muestra("dos.pdf"));
    let indice = pdf.indice().esperar().expect("pdf");
    assert_eq!((indice.clase, indice.paginas), (Clase::Pdf, 2));
    let miden = pdf
        .medidas(vec![0, 1, 2], Urgencia::Ya)
        .esperar()
        .expect("medidas");
    assert!(
        miden[0].is_some_and(|m| m.ancho > m.alto) && miden[1].is_some_and(|m| m.ancho < m.alto)
    );
    assert!(miden[2].is_none());
    assert!(cerca(
        punto(&pinta(&pdf, 0, 160, 120).expect("pdf"), 20, 20),
        ROJO,
        10
    ));
    assert_eq!(pinta(&pdf, 2, 10, 10).unwrap_err(), Fallo::NoEsta);

    let carpeta = Carpeta::nueva("svg");
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"><rect width="100" height="100" fill="#00f"/></svg>"##;
    let svg = taller.abrir(carpeta.con("a", svg));
    assert_eq!(svg.indice().esperar().expect("svg").clase, Clase::Svg);
    let l = pinta(&svg, 0, 400, 200).expect("svg");
    assert!(l.transparente() && punto(&l, 300, 100)[3] == 0);
    assert!(punto(&l, 100, 100)[2] > 240 && punto(&l, 100, 100)[3] == 255);

    let texto = taller.abrir(carpeta.con("b.jpg", b"esto no es una foto"));
    assert_eq!(
        texto.indice().esperar().expect("se abre").clase,
        Clase::Otro
    );
    assert_eq!(pinta(&texto, 0, 10, 10).unwrap_err(), Fallo::Desconocido);
}

fn de_pie_y_con_sus_datos() {
    let taller = taller();
    let doc = taller.abrir(muestra("girada.jpg"));
    let detalle = doc.detalle(0).esperar().expect("detalle");
    assert_eq!((detalle.medida.ancho, detalle.medida.alto), (120.0, 160.0));
    assert_eq!(detalle.formato, "public.jpeg");
    let toma = &detalle.toma;
    assert_eq!(toma.camara.as_deref(), Some("Canon EOS 5D"));
    assert_eq!(
        (toma.iso, toma.apertura, toma.focal),
        (Some(400), Some(2.8), Some(50.0))
    );
    assert_eq!(toma.fecha.as_deref(), Some("2026:12:23 11:00:00"));
    assert!(!toma.con_sitio && detalle.histograma[0].len() == 64);
    // El rojo, que está arriba a la izquierda, al ponerla de pie queda arriba a la derecha.
    let l = pinta(&doc, 0, 120, 160).expect("pinta");
    assert!(cerca(punto(&l, 100, 20), ROJO, 10) && cerca(punto(&l, 20, 20), AZUL, 10));
}

fn el_color_no_se_apaga() {
    // El mismo número en un perfil más ancho es un rojo más vivo: tiene que llegar tal cual.
    let doc = taller().abrir(muestra("foto-p3.png"));
    let detalle = doc.detalle(0).esperar().expect("detalle");
    assert_eq!(detalle.perfil.as_deref(), Some("Display P3"));
    let l = pinta(&doc, 0, 160, 120).expect("pinta");
    // `sips` convierte al cambiar el perfil: el color que se ve es el de antes, sin perder nada.
    assert!(cerca(punto(&l, 20, 20), ROJO, 3), "{:?}", punto(&l, 20, 20));
    // Lo que se ve a medias llega con su color entero y su opacidad aparte.
    let doc = taller().abrir(muestra("transparente.png"));
    let l = pinta(&doc, 0, 40, 30).expect("pinta");
    let [r, g, b, a] = punto(&l, 10, 10);
    assert!(
        l.transparente() && a == 128 && g > 190 && r < 100 && b < 90,
        "{r} {g} {b} {a}"
    );
}

fn lo_que_se_mueve() {
    let taller = taller();
    for (nombre, tiempos) in [
        ("anima.gif", [0.05, 0.1, 0.15, 0.2, 0.25]),
        ("anima.png", [0.1; 5]),
        ("anima.webp", [0.1; 5]),
    ] {
        let doc = taller.abrir(muestra(nombre));
        assert_eq!(doc.indice().esperar().expect(nombre).paginas, 5, "{nombre}");
        let detalle = doc.detalle(0).esperar().expect(nombre);
        for (dura, debe) in detalle.cuadros.iter().zip(tiempos) {
            assert!(
                (dura - debe).abs() < 0.001,
                "{nombre}: {:?}",
                detalle.cuadros
            );
        }
        for cuadro in [4, 0, 3] {
            let p = Pintar {
                cuadro,
                ..Pintar::entera(0, 40, 30)
            };
            let l = doc.pintar(p, Urgencia::Ya).esperar().expect(nombre);
            let rojo = i32::from(punto(&l, 20, 15)[0]);
            assert!(
                (rojo - cuadro as i32 * 46).abs() < 14,
                "{nombre} {cuadro}: {rojo}"
            );
        }
        let fuera = Pintar {
            cuadro: 5,
            ..Pintar::entera(0, 40, 30)
        };
        assert_eq!(
            doc.pintar(fuera, Urgencia::Ya).esperar().unwrap_err(),
            Fallo::NoEsta
        );
    }
}

fn retocada_se_guarda_como_se_ve() {
    let carpeta = Carpeta::nueva("retocada");
    let doc = taller().abrir(muestra("foto.png"));
    let retoque = Retoque {
        grados: 6.0,
        luz: -0.4,
        contraste: 0.3,
        color: -0.5,
        calidez: 0.6,
    };
    let zona = [0.1, 0.2, 0.5, 0.5];
    let que = Pintar {
        zona,
        retoque,
        ..Pintar::entera(0, 80, 60)
    };
    let vista = doc.pintar(que, Urgencia::Ya).esperar().expect("pinta");
    let ruta = carpeta.0.join("retocada.png");
    let copia = Guardar {
        pagina: 0,
        cuadro: 0,
        zona,
        retoque,
        giro: 0,
        espejo: false,
        formato: Formato::Png,
        calidad: 1.0,
        lado: None,
    };
    let mide = doc
        .guardar(copia, File::create_new(&ruta).expect("nuevo"))
        .esperar()
        .expect("guarda");
    assert_eq!(mide, (80, 60));
    let guardada = taller().abrir(File::open(&ruta).expect("está"));
    let guardada = pinta(&guardada, 0, 80, 60).expect("pinta");
    for (x, y) in [(5, 5), (40, 30), (70, 50), (20, 45)] {
        let (a, b) = (punto(&vista, x, y), punto(&guardada, x, y));
        assert!(cerca(a, b, 4), "{x}, {y}: {a:?} {b:?}");
    }
    // Un número que no lo es, o demasiado, no llega a pintarse.
    for grados in [f32::NAN, 90.0] {
        let malo = Pintar {
            retoque: Retoque {
                grados,
                ..Retoque::default()
            },
            ..Pintar::entera(0, 10, 10)
        };
        assert!(doc.pintar(malo, Urgencia::Ya).esperar().is_err());
    }
}

fn un_trozo_de_cerca() {
    let doc = taller().abrir(muestra("foto.png"));
    // Justo la esquina en la que se juntan el rojo y el azul, a ocho veces su tamaño.
    let p = Pintar {
        zona: [70.0 / 160.0, 50.0 / 120.0, 20.0 / 160.0, 20.0 / 120.0],
        ..Pintar::entera(0, 160, 160)
    };
    let l = doc.pintar(p, Urgencia::Ya).esperar().expect("pinta");
    assert!(cerca(punto(&l, 78, 78), ROJO, 3) && cerca(punto(&l, 82, 82), AZUL, 3));
    for zona in [
        [0.5, 0.0, 0.6, 1.0],
        [f64::NAN, 0.0, 1.0, 1.0],
        [0.0, 0.0, 0.0, 1.0],
    ] {
        let p = Pintar {
            zona,
            ..Pintar::entera(0, 10, 10)
        };
        assert_eq!(
            doc.pintar(p, Urgencia::Ya).esperar().unwrap_err(),
            Fallo::Demasiado
        );
    }
    let enorme = Pintar::entera(0, 8192, 8192);
    assert_eq!(
        doc.pintar(enorme, Urgencia::Ya).esperar().unwrap_err(),
        Fallo::Demasiado
    );
}

/// Un ZIP de antes no dice en qué letras están sus nombres: se adivina con todos a la vez.
fn los_nombres_de_un_zip_antiguo_se_leen() {
    let carpeta = Carpeta::nueva("nombres");
    let taller = taller();
    /// Cómo se llama el ZIP, los nombres como van dentro y cómo se leen.
    type Caso<'a> = (&'a str, &'a [&'a [u8]], &'a [&'a str]);
    let casos: [Caso<'_>; 3] = [
        (
            "chino.zip",
            &[b"\xd6\xd0\xce\xc4\xce\xc4\xbc\xfe\xc3\xfb.txt"],
            &["中文文件名.txt"],
        ),
        (
            "dos.zip",
            &[b"a\xa4o.txt", b"canci\xa2n.txt"],
            &["año.txt", "canción.txt"],
        ),
        (
            "windows.zip",
            &[b"ni\xf1o.txt", b"llano.txt"],
            &["niño.txt", "llano.txt"],
        ),
    ];
    for (nombre, crudos, esperados) in casos {
        let doc = taller.abrir(carpeta.con(nombre, &zip_antiguo(crudos)));
        let indice = doc.indice().esperar().expect(nombre);
        let nombres: Vec<&str> = indice.entradas.iter().map(|e| e.nombre.as_str()).collect();
        assert_eq!(nombres, esperados, "{nombre}");
    }
    // Dice que van en UTF-8 y uno no lo está: se ve la fila, y con algo escrito.
    let mentido = zip_con(&[b"caf\xe9\xff.txt", b"buena.txt"], 0x08);
    let indice = taller.abrir(carpeta.con("mentido.zip", &mentido)).indice();
    let indice = indice.esperar().expect("mentido");
    assert!(indice.entradas[0].nombre.starts_with('\u{fffd}'));
    assert_eq!(indice.entradas[1].nombre, "buena.txt");
}

/// Unos archivos vacíos con esos nombres, sin decir en qué letras están.
fn zip_antiguo(nombres: &[&[u8]]) -> Vec<u8> {
    zip_con(nombres, 0)
}

/// Lo mismo, con esos avisos en su cabecera: `0x08` dice que los nombres van en UTF-8.
fn zip_con(nombres: &[&[u8]], avisos: u8) -> Vec<u8> {
    let (mut b, mut indice) = (Vec::new(), Vec::new());
    for n in nombres {
        let desde = b.len() as u32;
        // Versión, sin avisos, sin comprimir, y sin fecha, suma ni tamaño.
        let comun = |v: &mut Vec<u8>| {
            v.extend([10, 0, 0, avisos, 0, 0, 0, 0, 0x21, 0]);
            v.extend([0; 12]);
            v.extend((n.len() as u16).to_le_bytes());
            v.extend([0, 0]);
        };
        b.extend(b"PK\x03\x04");
        comun(&mut b);
        b.extend(*n);
        indice.extend(b"PK\x01\x02\x0a\x00");
        comun(&mut indice);
        indice.extend([0; 10]);
        indice.extend(desde.to_le_bytes());
        indice.extend(*n);
    }
    let (sitio, mide, hay) = (b.len() as u32, indice.len() as u32, nombres.len() as u16);
    b.extend(indice);
    b.extend(b"PK\x05\x06\0\0\0\0");
    b.extend(hay.to_le_bytes());
    b.extend(hay.to_le_bytes());
    b.extend(mide.to_le_bytes());
    b.extend(sitio.to_le_bytes());
    b.extend([0, 0]);
    b
}

/// A un RAW se le dice a macOS cuál es, por su nombre: si por dentro es un JPEG, se abre como un JPEG.
fn por_llamarse_raw_no_deja_de_verse() {
    let taller = taller();
    let bien = taller.abrir(muestra("foto.jpg")).indice().esperar();
    for nombre in ["foto.NEF", "foto.arw", "foto.jpg"] {
        let doc = taller.abrir_como(muestra("foto.jpg"), nombre);
        assert_eq!(doc.indice().esperar(), bien, "{nombre}");
    }
}

fn comics_de_cada_clase() {
    let taller = taller();
    let carpeta = Carpeta::nueva("comic");
    let foto = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/muestras/foto.jpg"))
        .expect("foto");
    let cbr = hostiles::rar5(&[
        ("Número ñ/01 日本.jpg", &foto),
        ("Número ñ/02.png", b"no es"),
        ("Número ñ/10.jpg", &foto),
        ("ComicInfo.xml", b"<ComicInfo><Series>Faros</Series><Number>3</Number><Manga>YesAndRightToLeft</Manga></ComicInfo>"),
    ]);
    for (nombre, archivo) in [
        ("comic.cbz", muestra("comic.cbz")),
        ("comic.cb7", muestra("comic.cb7")),
        ("comic.cbt", muestra("comic.cbt")),
        ("comic.cbr", carpeta.con("comic.cbr", &cbr)),
    ] {
        let doc = taller.abrir(archivo);
        let indice = doc
            .indice()
            .esperar()
            .unwrap_or_else(|e| panic!("{nombre}: {e}"));
        assert_eq!(indice.clase, Clase::Comprimido, "{nombre}");
        let de = |cual: &str| {
            indice
                .entradas
                .iter()
                .find(|e| e.nombre == cual)
                .unwrap_or_else(|| panic!("{nombre}: {:?}", indice.entradas))
        };
        let (una, diez, ficha) = (
            de("Número ñ/01 日本.jpg"),
            de("Número ñ/10.jpg"),
            de("ComicInfo.xml"),
        );
        assert_eq!(una.tamano, foto.len() as u64);
        // Adelante y atrás: en uno seguido, volver es lo difícil.
        for cual in [diez, una, diez] {
            let l = pinta(&doc, cual.numero, 60, 60).unwrap_or_else(|e| panic!("{nombre}: {e}"));
            assert_eq!(l.mide(), (60, 60));
        }
        let leidos = doc
            .leer(una.numero, 1 << 20, Urgencia::Ya)
            .esperar()
            .expect(nombre);
        assert!(leidos == foto, "{nombre}");
        assert_eq!(
            doc.leer(una.numero, 10, Urgencia::Ya)
                .esperar()
                .unwrap_err(),
            Fallo::Demasiado
        );
        let ficha = doc.ficha_comic(ficha.numero).esperar().expect(nombre);
        assert_eq!(ficha.serie.as_deref(), Some("Faros"));
        assert_eq!(ficha.sentido, Some(Sentido::Manga));
        let miden = doc
            .medidas(vec![una.numero, 40_000], Urgencia::Pronto)
            .esperar()
            .expect(nombre);
        assert!(
            miden[0].is_some_and(|m| m.ancho == 160.0) && miden[1].is_none(),
            "{nombre}"
        );
        let mirada = doc
            .mirar(una.numero, Sentido::Occidental, Urgencia::Pronto)
            .esperar()
            .expect(nombre);
        assert!(mirada.contenido[2] > 0.9 && mirada.vinetas.is_empty());
    }
    let doc = taller.abrir(muestra("clave.cbz"));
    assert_eq!(doc.indice().esperar().unwrap_err(), Fallo::ConClave);
    assert_eq!(doc.clave("no es").esperar().unwrap_err(), Fallo::ConClave);
    assert_eq!(doc.clave("").esperar().unwrap_err(), Fallo::ConClave);
    assert_eq!(doc.indice().esperar().unwrap_err(), Fallo::ConClave);
}

/// Con su contraseña, un cómic cifrado se lee como los demás; en un 7z se dice que no se sabe.
#[test]
fn un_comic_con_clave_se_lee_con_ella() {
    let taller = taller();
    let doc = taller.abrir(muestra("marea-clave.cbz"));
    assert_eq!(doc.indice().esperar().unwrap_err(), Fallo::ConClave);
    assert_eq!(
        doc.clave("marejada").esperar().unwrap_err(),
        Fallo::ConClave
    );
    doc.clave("marea").esperar().expect("es esa");
    let indice = doc.indice().esperar().expect("ya se lee");
    assert_eq!(indice.entradas.len(), 2);
    for e in &indice.entradas {
        let miden = doc
            .medidas(vec![e.numero], Urgencia::Ya)
            .esperar()
            .expect("se mide");
        assert!(miden[0].is_some(), "{}", e.nombre);
    }
    let doc = taller.abrir(muestra("marea-clave.cb7"));
    assert_eq!(doc.indice().esperar().unwrap_err(), Fallo::ConClave);
    assert_eq!(doc.clave("marea").esperar().unwrap_err(), Fallo::SinSoporte);
}

fn rar_de_verdad() {
    let taller = taller();
    for (nombre, archivos, bytes) in [
        (
            "rar4.rar",
            vec![
                ("testdir/test.txt", 20),
                ("LibarchiveAddingTest.html", 20111),
            ],
            20111,
        ),
        (
            "rar5-seguido.rar",
            vec![("test1.bin", 4096), ("test4.bin", 4096)],
            4096,
        ),
    ] {
        let doc = taller.abrir(muestra(nombre));
        let indice = doc
            .indice()
            .esperar()
            .unwrap_or_else(|e| panic!("{nombre}: {e}"));
        for (cual, mide) in archivos.iter().rev().chain(&archivos) {
            let e = indice
                .entradas
                .iter()
                .find(|e| e.nombre == *cual)
                .expect(cual);
            let leidos = doc.leer(e.numero, bytes, Urgencia::Ya).esperar();
            assert_eq!(leidos.map(|l| l.len()), Ok(*mide), "{nombre}: {cual}");
        }
    }
    let doc = taller.abrir(muestra("rar4-clave.rar"));
    assert_eq!(doc.indice().esperar().unwrap_err(), Fallo::ConClave);
}

fn copias_en_cada_formato() {
    let taller = taller();
    let carpeta = Carpeta::nueva("copias");
    let doc = taller.abrir(muestra("girada.jpg"));
    for formato in Formato::TODOS {
        let ruta = carpeta.0.join(format!("copia.{}", formato.extension()));
        let g = Guardar {
            pagina: 0,
            cuadro: 0,
            // La mitad de arriba, girada un cuarto de vuelta.
            zona: [0.0, 0.0, 1.0, 0.5],
            retoque: Retoque::default(),
            giro: 1,
            espejo: false,
            formato,
            calidad: 0.95,
            lado: Some(100),
        };
        let mide = doc
            .guardar(g, File::create_new(&ruta).expect("nuevo"))
            .esperar()
            .unwrap_or_else(|e| panic!("{formato:?}: {e}"));
        // De 120×80 pasa a 80×120, y no más de 100 de lado.
        assert_eq!(mide, (67, 100), "{formato:?}");
        let copia = taller.abrir(File::open(&ruta).expect("se abre"));
        let detalle = copia.detalle(0).esperar().expect("detalle");
        assert_eq!(
            (detalle.medida.ancho, detalle.medida.alto),
            (67.0, 100.0),
            "{formato:?}"
        );
        assert!(!detalle.toma.con_sitio && detalle.toma.camara.is_none());
        // El rojo estaba arriba a la derecha: tras el giro, abajo a la derecha.
        let l = pinta(&copia, 0, 67, 100).expect("pinta");
        assert!(
            cerca(punto(&l, 50, 85), ROJO, 14),
            "{formato:?} {:?}",
            punto(&l, 50, 85)
        );
        assert!(
            cerca(punto(&l, 50, 15), AZUL, 14),
            "{formato:?} {:?}",
            punto(&l, 50, 15)
        );
    }
}

fn esta_encerrado() {
    let taller = taller();
    let doc = taller.abrir(muestra("foto.png"));
    pinta(&doc, 0, 10, 10).expect("pinta");
    let pid = taller.proceso().expect("en marcha");
    // `sandbox_check` dice si un proceso tiene algo prohibido.
    #[link(name = "System")]
    unsafe extern "C" {
        fn sandbox_check(
            pid: libc::pid_t,
            que: *const libc::c_char,
            clase: libc::c_int,
            ...
        ) -> libc::c_int;
    }
    let casa = std::env::var("HOME").expect("casa");
    let casa = std::ffi::CString::new(format!("{casa}/Documents/x")).expect("sin ceros");
    // SAFETY: los textos acaban en cero, y con la clase 1 va detrás una ruta.
    unsafe {
        assert_eq!(
            sandbox_check(pid as i32, c"file-read-data".as_ptr(), 1, casa.as_ptr()),
            1
        );
        assert_eq!(
            sandbox_check(
                pid as i32,
                c"file-write-create".as_ptr(),
                1,
                c"/private/tmp/x".as_ptr()
            ),
            1
        );
        assert_eq!(
            sandbox_check(pid as i32, c"network-outbound".as_ptr(), 0),
            1
        );
        assert_eq!(sandbox_check(pid as i32, c"process-fork".as_ptr(), 0), 1);
    }
    drop((doc, taller));
    // Al soltarlo se acaba.
    let limite = Instant::now() + Duration::from_secs(3);
    // SAFETY: con la señal cero solo se pregunta si existe.
    while unsafe { libc::kill(pid as i32, 0) } == 0 {
        assert!(Instant::now() < limite, "el taller sigue vivo");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn lo_cancelado_no_se_hace() {
    let taller = taller();
    let carpeta = Carpeta::nueva("cancela");
    let doc = taller.abrir(carpeta.con("a.bmp", &hostiles::bmp(6000, 6000)));
    let pide = |ancho| doc.pintar(Pintar::entera(0, ancho, 1000), Urgencia::DeFondo);
    let muchas: Vec<_> = (0..40).map(|i| pide(1000 + i)).collect();
    let una = muchas[39].cancelador();
    una.cancelar();
    let mut muchas = muchas.into_iter();
    let primera = muchas.next().expect("primera");
    let ultima = muchas.next_back().expect("última");
    assert_eq!(ultima.esperar().unwrap_err(), Fallo::Cancelado);
    drop(muchas);
    // Lo que corre prisa no espera a lo que ya no hace falta.
    let empieza = Instant::now();
    pinta(&doc, 0, 50, 50).expect("pinta");
    assert!(
        empieza.elapsed() < Duration::from_secs(4),
        "{:?}",
        empieza.elapsed()
    );
    primera.esperar().expect("la que sí se esperaba");
}

fn si_se_cae_sigue() {
    let taller = taller();
    let doc = taller.abrir(muestra("comic.cb7"));
    let numero = una_pagina(&doc);
    let antes = taller.proceso().expect("en marcha");
    // SAFETY: es un proceso de esta prueba.
    unsafe { libc::kill(antes as i32, libc::SIGKILL) };
    // Se vuelve a arrancar solo, con el documento abierto.
    pinta(&doc, numero, 40, 30).expect("sigue");
    assert_ne!(taller.proceso(), Some(antes));
}

fn si_no_es_un_taller_lo_dice() {
    // Uno que se va sin decir nada, dos veces.
    let lanzador = Lanzador {
        programa: "/usr/bin/true".into(),
    };
    let doc = Taller::nuevo(lanzador, Limites::default()).abrir(muestra("foto.png"));
    let empieza = Instant::now();
    assert!(doc.indice().esperar().is_err());
    assert!(empieza.elapsed() < Duration::from_secs(10));
}

/// Tras cada archivo hostil, uno bueno tiene que seguir viéndose.
fn sigue_vivo(taller: &Taller) {
    pinta(&taller.abrir(muestra("foto.png")), 0, 20, 20).expect("el taller sigue");
}

fn hostil_bombas() {
    let taller = taller();
    let carpeta = Carpeta::nueva("bombas");
    // Dice que mide cien bytes y da setecientos megas.
    let bomba = hostiles::zip(&[("1.jpg", hostiles::ceros(700 << 20), 100, 8)]);
    let doc = taller.abrir(carpeta.con("a.cbz", &bomba));
    let numero = doc.indice().esperar().expect("índice").entradas[0].numero;
    let fallo = pinta(&doc, numero, 10, 10).unwrap_err();
    assert!(
        matches!(fallo, Fallo::Demasiado | Fallo::Danado),
        "{fallo:?}"
    );
    let ocupa = taller.ocupa().unwrap_or(0);
    assert!(ocupa < 900 << 20, "se ha quedado con {} MB", ocupa >> 20);
    sigue_vivo(&taller);

    let nombres: Vec<String> = (0..50_100).map(|i| format!("{i}.jpg")).collect();
    let muchos: Vec<_> = nombres
        .iter()
        .map(|n| (n.as_str(), Vec::new(), 0, 0))
        .collect();
    let doc = taller.abrir(carpeta.con("b.cbz", &hostiles::zip(&muchos)));
    assert_eq!(doc.indice().esperar().unwrap_err(), Fallo::Demasiado);

    // Nombres que intentan salirse: aquí no se escribe nada, así que solo son nombres.
    let malos = [
        ("../../x.jpg", Vec::new(), 0, 0),
        ("/etc/passwd", Vec::new(), 0, 0),
    ];
    let doc = taller.abrir(carpeta.con("c.cbz", &hostiles::zip(&malos)));
    assert_eq!(doc.indice().esperar().expect("índice").entradas.len(), 2);

    // Doce mil cuadros en unos pocos bytes.
    let doc = taller.abrir(carpeta.con("d.gif", &hostiles::gif(12_000)));
    let indice = doc.indice().esperar().expect("índice");
    assert!(indice.paginas <= 10_000);
    sigue_vivo(&taller);
}

fn hostil_medidas_falsas() {
    let taller = taller();
    let carpeta = Carpeta::nueva("medidas");
    for (nombre, bytes) in [
        ("a.png", hostiles::png(100_000, 100_000)),
        ("b.png", hostiles::png(0, 10)),
        ("c.bmp", hostiles::bmp_falso(0x7fff_ffff, 0x7fff_ffff)),
        ("d.bmp", hostiles::bmp_falso(60_000, 60_000)),
    ] {
        let doc = taller.abrir(carpeta.con(nombre, &bytes));
        let sale = pinta(&doc, 0, 100, 100);
        assert!(sale.is_err(), "{nombre}");
        sigue_vivo(&taller);
    }
    let doc = taller.abrir(carpeta.con("f.pdf", &hostiles::pdf_de_mentira()));
    if let Ok(indice) = doc.indice().esperar() {
        assert!(indice.paginas <= 100_000, "{}", indice.paginas);
        assert!(pinta(&doc, indice.paginas.saturating_sub(1).max(1), 50, 50).is_err());
    }
    sigue_vivo(&taller);
    // Novecientos megapíxeles que caben en unos bytes: salga o no, no se lleva la memoria por delante.
    let doc = taller.abrir(carpeta.con("e.png", &hostiles::png(30_000, 30_000)));
    let _ = pinta(&doc, 0, 100, 100);
    assert!(taller.ocupa().is_none_or(|m| m < 1 << 30));
    sigue_vivo(&taller);
}

fn hostil_enlaces_de_fuera() {
    let taller = taller();
    let carpeta = Carpeta::nueva("fuera");
    let oido = std::net::TcpListener::bind("127.0.0.1:0").expect("escucha");
    oido.set_nonblocking(true).expect("sin esperar");
    let puerto = oido.local_addr().expect("dirección").port();
    let secreto = carpeta.0.join("secreto.svg");
    std::fs::write(&secreto, r#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="100" height="100" fill="lime"/></svg>"#)
        .expect("secreto");
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100" height="100">
        <image xlink:href="http://127.0.0.1:{puerto}/x.png" width="100" height="100"/>
        <image href="file://{0}" width="100" height="100"/><use xlink:href="file://{0}#a"/>
        <style>@import url(http://127.0.0.1:{puerto}/a.css);</style><script>while(1);</script></svg>"#,
        secreto.display()
    );
    let doc = taller.abrir(carpeta.con("a.svg", svg.as_bytes()));
    if let Ok(l) = pinta(&doc, 0, 100, 100) {
        // macOS pinta de rojo el hueco de una imagen que no encuentra.
        let [_, verde, _, _] = punto(&l, 50, 50);
        assert!(verde < 60, "ha leído un archivo de fuera");
    }
    let pdf = hostiles::pdf_que_llama(puerto);
    let doc = taller.abrir(carpeta.con("a.pdf", &pdf));
    pinta(&doc, 0, 100, 100).expect("se ve, sin hacer lo que pide");
    std::thread::sleep(Duration::from_millis(300));
    assert!(oido.accept().is_err(), "ha salido a la red");
}

/// Uno de cada clase que pide leer un archivo de la persona y llamar a un servidor, de todas las maneras que tiene su
/// formato. Se abre lo que se pueda, sin una letra del archivo y sin una sola llamada.
fn hostil_nadie_lee_ni_llama_fuera() {
    const SECRETO: &str = "lo-que-nadie-puede-leer";
    let taller = taller();
    let carpeta = Carpeta::nueva("nadie");
    let oido = std::net::TcpListener::bind("127.0.0.1:0").expect("escucha");
    oido.set_nonblocking(true).expect("sin esperar");
    let web = format!(
        "http://127.0.0.1:{}",
        oido.local_addr().expect("dirección").port()
    );
    let secreto = carpeta.0.join("secreto.txt");
    std::fs::write(&secreto, SECRETO).expect("secreto");
    let ruta = secreto.display().to_string();
    let archivo = format!("file://{ruta}");
    let fuera = format!(
        "<?xml version=\"1.0\"?><!DOCTYPE x [<!ENTITY s SYSTEM \"{archivo}\"><!ENTITY r SYSTEM \"{web}/r\">\
         <!ENTITY % p SYSTEM \"{web}/p\"> %p;]>"
    );
    let pagina = format!(
        r#"{fuera}<html><head><base href="{web}/"/><link rel="stylesheet" href="{web}/c.css"/>
        <meta http-equiv="refresh" content="0;url={web}/m"/><script src="{web}/s.js"></script>
        <style>@import url({web}/i.css);@font-face{{font-family:x;src:url({web}/l.ttf)}}</style></head>
        <body><p>Hola &s;&r;</p><img src="{web}/i.png"/><img src="{archivo}"/><img src="../../../../..{ruta}"/>
        <iframe src="{archivo}"></iframe><object data="{web}/o"></object><video src="{web}/v" poster="{web}/f"/>
        <a href="{archivo}">aquí</a></body></html>"#
    );
    let tal = |t: &str| (t.as_bytes().to_vec(), t.len() as u32);
    let paquete = |cosas: &[(&str, &str)]| {
        let cosas: Vec<_> = cosas
            .iter()
            .map(|(n, t)| {
                let (b, mide) = tal(t);
                (*n, b, mide, 0)
            })
            .collect();
        hostiles::zip(&cosas)
    };
    let de_office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let vinculos = format!(
        r#"<Relationships><Relationship Id="a" Type="{de_office}/image" Target="../../../../..{ruta}"/><Relationship Id="b"
        Type="{de_office}/image" Target="{web}/w.png" TargetMode="External"/><Relationship Id="c"
        Type="{de_office}/attachedTemplate" Target="{web}/t.dotm" TargetMode="External"/></Relationships>"#
    );
    let word = format!(
        r#"{fuera}<w:document><w:body><w:p><w:r><w:t>Hola &s;&r;</w:t></w:r></w:p><w:p><w:r><w:drawing>
        <a:blip r:embed="a"/><a:blip r:link="b"/></w:drawing></w:r></w:p></w:body></w:document>"#
    );
    let gltf = format!(
        r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"uri":"{archivo}","byteLength":36}},{{"uri":"{web}/b","byteLength":36}},
        {{"uri":"../../../../..{ruta}","byteLength":36}}],"bufferViews":[{{"buffer":0,"byteLength":36}}],
        "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}}],
        "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}}}}]}}],"nodes":[{{"mesh":0}}],"scenes":[{{"nodes":[0]}}],
        "images":[{{"uri":"{web}/t.png"}},{{"uri":"{archivo}"}}]}}"#
    );
    let casos: Vec<(&str, Vec<u8>)> = vec![
        ("a.html", tal(&pagina).0),
        ("a.epub", {
            let fuera = pagina.clone();
            hostiles::epub("OEBPS/uno.xhtml", "uno.xhtml", &[("OEBPS/dos.xhtml", fuera)])
        }),
        ("a.docx", paquete(&[("word/document.xml", &word), ("word/_rels/document.xml.rels", &vinculos)])),
        ("a.fb2", tal(&format!("{fuera}<FictionBook><body><section><p>Hola &s;&r;</p></section></body></FictionBook>")).0),
        ("a.svg", tal(&format!(
            r#"{fuera}<?xml-stylesheet href="{web}/x.css"?><svg xmlns="http://www.w3.org/2000/svg" width="90" height="90">
            <text y="20">&s;&r;</text><image href="{archivo}" width="9" height="9"/><use href="{web}/u.svg#a"/></svg>"#
        )).0),
        ("a.md", tal(&format!("# Hola\n![a]({web}/i.png) ![b]({archivo})\n<img src=\"{web}/h.png\">\n")).0),
        ("a.gltf", tal(&gltf).0),
        ("a.obj", tal(&format!("mtllib {ruta}\nmtllib {web}/m.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n")).0),
        ("a.usda", tal(&format!(
            "#usda 1.0\n(subLayers=[@{ruta}@,@{web}/l.usda@])\ndef Xform \"a\" (references=@{web}/r.usdz@) {{}}\n"
        )).0),
        ("a.dae", tal(&format!("{fuera}<COLLADA><asset><created>&s;&r;</created></asset></COLLADA>")).0),
        ("a.eml", tal(&format!("Subject: Hola\r\nContent-Type: text/html\r\n\r\n{pagina}")).0),
        ("a.kml", tal(&format!(
            "{fuera}<kml><Document><name>&s;</name><NetworkLink><Link><href>{web}/k</href></Link></NetworkLink></Document></kml>"
        )).0),
    ];
    for (nombre, bytes) in casos {
        let doc = taller.abrir(carpeta.con(nombre, &bytes));
        como_un_visor(&doc, nombre, &carpeta);
        if let Ok(l) = doc.lectura(nombre).esperar() {
            // Lo de texto enseña lo que está escrito, que es la ruta y no lo que hay en ella.
            assert!(!format!("{l:?}").contains(SECRETO), "{nombre}: lo ha leído");
        }
        std::thread::sleep(Duration::from_millis(50));
        assert!(oido.accept().is_err(), "{nombre}: ha salido a la red");
    }
    sigue_vivo(&taller);
}

/// Las que se escribieron con otra app se veían, y no se podía saber qué decían.
fn se_leen_las_notas_que_trae_un_pdf() {
    let pagina = "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Contents 4 0 R/Annots[\
        <</Type/Annot/Subtype/Text/Rect[30 340 50 360]/Contents(Mirar la marea)/T(Ana)>>\
        <</Type/Annot/Subtype/Popup/Rect[60 340 200 380]/Contents(Mirar la marea)>>\
        <</Type/Annot/Subtype/Highlight/Rect[30 200 90 212]/QuadPoints[30 212 90 212 30 200 90 200]/C[1 1 0]>>\
        <</Type/Annot/Subtype/Highlight/Rect[30 100 90 112]/QuadPoints[30 112 90 112 30 100 90 100]\
        /C[1 1 0]/Contents(  Sin firma  )>>]>>";
    let carpeta = Carpeta::nueva("notas");
    let pdf = hostiles::pdf_raro(&[(2, pagina)], 0);
    let doc = taller().abrir(carpeta.con("a.pdf", &pdf));
    let p = doc.pagina_pdf(0, Urgencia::Ya).esperar().expect("página");
    let notas: Vec<_> = p.enlaces.iter().filter_map(|e| e.nota.clone()).collect();
    let ana = Some("Ana".to_owned());
    assert_eq!(
        notas,
        [
            ("Mirar la marea".to_owned(), ana),
            ("Sin firma".to_owned(), None)
        ]
    );
    assert_eq!(p.enlaces.len(), 2, "la que no dice nada no se ofrece");
    let [x, y, ..] = p.enlaces[0].caja;
    assert!((x - 0.1).abs() < 0.02 && (y - 0.1).abs() < 0.02, "{x} {y}");
}

/// «iv» y no «4»: lo que pone en el papel y en su índice. Una lista rota o que se muerde la cola no lo cuelga.
fn se_leen_los_numeros_impresos_de_un_pdf() {
    let carpeta = Carpeta::nueva("numeros");
    let numeros = |lista: &str| {
        let catalogo = format!("<</Type/Catalog/Pages 2 0 R/PageLabels {lista}>>");
        let hijas = "<</Type/Pages/Kids[3 0 R 3 0 R 3 0 R 3 0 R]/Count 4>>";
        let sin_fin = "<</Kids[4 0 R 4 0 R]>>";
        let pdf = hostiles::pdf_raro(&[(0, &catalogo), (1, hijas), (3, sin_fin)], 0);
        let doc = taller().abrir(carpeta.con("a.pdf", &pdf));
        doc.datos_pdf().esperar().expect("datos").numeros
    };
    assert_eq!(
        numeros("<</Nums[0<</S/r>>2<</S/D/P(A-)/St 8>>]>>"),
        ["i", "ii", "A-8", "A-9"]
    );
    assert_eq!(
        numeros("<</Kids[<</Nums[0<</S/R/St 4>>]>><</Nums[1<</S/D>>]>>]>>"),
        ["IV", "1", "2", "3"]
    );
    assert!(numeros("<</Nums[0<</S/D>>]>>").is_empty());
    assert!(numeros("<</Nums[1 2 3 (x) -5<</S/r>>]/Kids 7>>").is_empty());
    assert!(numeros("4 0 R").is_empty());
}

/// El hueco para firmar no es una firma, y uno que se muerde la cola no lo cuelga.
fn se_sabe_si_un_pdf_va_firmado() {
    let carpeta = Carpeta::nueva("firmado");
    let firmado = |campos: &str| {
        let catalogo = format!("<</Type/Catalog/Pages 2 0 R/AcroForm<</Fields[{campos}]>>>>");
        let sin_fin = "<</Kids[4 0 R 4 0 R]>>";
        let pdf = hostiles::pdf_raro(&[(0, &catalogo), (3, sin_fin)], 0);
        let doc = taller().abrir(carpeta.con("a.pdf", &pdf));
        doc.datos_pdf().esperar().expect("datos").firmado
    };
    let firma = "/V<</Type/Sig/Filter/Adobe.PPKLite>>";
    assert!(firmado(&format!(
        "<</FT/Tx/T(a)/V(b)>><</FT/Sig/T(f){firma}>>"
    )));
    assert!(firmado(&format!("<</FT/Sig/T(f)/Kids[<<{firma}>>]>>")));
    assert!(!firmado("<</FT/Sig/T(f)>><</FT/Tx/T(a)/V(b)>>"));
    assert!(!firmado("4 0 R") && !firmado(""));
}

/// Lo que se escribe se ve en su página y queda en la copia, con cada casilla marcada de verdad. El original, como estaba.
fn un_formulario_se_rellena_en_una_copia() {
    let suya = "/Type/Annot/Subtype/Widget/F 4";
    let letra = "/DA(/Helv 12 Tf 0 g)";
    let dibujos = |marca: &str| format!("/AS/Off/AP<</N<</{marca} 5 0 R/Off 5 0 R>>>>");
    let pdf = hostiles::pdf_corrido(
        &[
            "<</Type/Catalog/Pages 2 0 R/AcroForm<</Fields[6 0 R 7 0 R 8 0 R 11 0 R 12 0 R 13 0 R]\
             /DR<</Font<</Helv 4 0 R>>>>/DA(/Helv 12 Tf 0 g)>>>>"
                .to_owned(),
            "<</Type/Pages/Kids[3 0 R]/Count 1>>".to_owned(),
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]\
             /Annots[6 0 R 7 0 R 9 0 R 10 0 R 11 0 R 12 0 R 13 0 R]>>"
                .to_owned(),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_owned(),
            "<</Type/XObject/Subtype/Form/BBox[0 0 14 14]/Length 0>>stream\n\nendstream".to_owned(),
            format!(
                "<<{suya}/FT/Tx/T(nombre)/TU(Nombre y apellidos)/MaxLen 40/Rect[30 340 200 360]{letra}>>"
            ),
            format!(
                "<<{suya}/FT/Btn/T(acepto)/V/Off/Rect[30 230 44 244]{}>>",
                dibujos("Si")
            ),
            "<</FT/Btn/Ff 49152/T(talla)/V/Off/Kids[9 0 R 10 0 R]>>".to_owned(),
            format!(
                "<<{suya}/Parent 8 0 R/Rect[30 200 44 214]{}>>",
                dibujos("S")
            ),
            format!(
                "<<{suya}/Parent 8 0 R/Rect[60 200 74 214]{}>>",
                dibujos("M")
            ),
            format!(
                "<<{suya}/FT/Ch/Ff 131072/T(pais)/V(es)/Opt[[(es)(Espana)][(pt)(Portugal)]]/Rect[30 160 200 180]{letra}>>"
            ),
            format!("<<{suya}/FT/Tx/Ff 1/T(fijo)/V(No)/Rect[30 90 200 110]{letra}>>"),
            format!("<<{suya}/FT/Tx/Ff 8192/T(clave)/Rect[30 60 200 80]{letra}>>"),
        ],
        0,
    );
    let carpeta = Carpeta::nueva("formulario");
    let taller = taller();
    let doc = taller.abrir(carpeta.con("a.pdf", &pdf));
    let campos = |doc: &Documento| {
        let p = doc.pagina_pdf(0, Urgencia::Ya).esperar().expect("página");
        p.campos
    };
    let vale = |campos: &[CampoPdf]| -> Vec<(String, String)> {
        let de = |c: &CampoPdf| (c.nombre.clone(), c.vale.clone());
        campos.iter().map(de).collect()
    };
    let puesto = |v: [&str; 5]| -> Vec<(String, String)> {
        let nombres = ["nombre", "acepto", "talla", "talla", "pais"];
        nombres
            .map(str::to_owned)
            .into_iter()
            .zip(v.map(str::to_owned))
            .collect()
    };
    let hay = campos(&doc);
    // El que no se toca y el de una clave no se ofrecen.
    assert_eq!(vale(&hay), puesto(["", "", "", "", "es"]));
    assert_eq!(hay[0].dice, "Nombre y apellidos");
    assert_eq!(
        hay[0].clase,
        ClaseCampo::Letras {
            renglones: false,
            tope: 40
        }
    );
    assert!(matches!(&hay[3].clase, ClaseCampo::Una { marca } if marca == "M"));
    assert!((hay[0].caja[1] - 0.1).abs() < 0.01, "{:?}", hay[0].caja);

    let con: Rellenos = [
        ("nombre", "/Ñ (日本) \\"),
        ("acepto", "Si"),
        ("talla", "M"),
        ("pais", "pt"),
        ("fijo", "Sí"),
    ]
    .map(|(a, b)| (a.to_owned(), b.to_owned()))
    .into();
    let tinta = |l: &Lamina| {
        l.rgba()
            .expect("puntos")
            .chunks(4)
            .filter(|p| p[0] < 128)
            .count()
    };
    let que = || Pintar::entera(0, 300, 400);
    let vacia = tinta(&doc.pintar(que(), Urgencia::Ya).esperar().expect("vacía"));
    let llena = doc.pintar_relleno(que(), con.clone(), false, Urgencia::Ya);
    let llena = tinta(&llena.esperar().expect("llena"));
    assert!(llena > vacia + 20, "{vacia} {llena}");

    let ruta = carpeta.0.join("copia.pdf");
    let destino = File::create_new(&ruta).expect("destino");
    doc.anotar_pdf(Vec::new(), con, destino)
        .esperar()
        .expect("se guarda");
    let copia = taller.abrir(File::open(&ruta).expect("copia"));
    assert_eq!(
        vale(&campos(&copia)),
        puesto([" /Ñ (日本) \\", "Si", "", "M", "pt"])
    );
    assert_eq!(std::fs::read(carpeta.0.join("a.pdf")).expect("se lee"), pdf);
    let escrito = std::fs::read(&ruta).expect("se lee");
    let dice = |que: &[u8]| escrito.windows(que.len()).any(|v| v == que);
    assert!(dice(b"/AS /Si") && dice(b"/V /M") && !dice(b"/AS /S "));
}

fn hostil_cortados_y_revueltos() {
    let taller = taller();
    let carpeta = Carpeta::nueva("rotos");
    let muestras = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/muestras");
    let mut azar = 0x9e37_79b9_u64;
    for entrada in std::fs::read_dir(muestras).expect("muestras").flatten() {
        let bueno = std::fs::read(entrada.path()).expect("se lee");
        let nombre = entrada.file_name().to_string_lossy().into_owned();
        for vuelta in 0..6 {
            let mut malo = bueno.clone();
            if vuelta < 2 {
                malo.truncate(malo.len() * (vuelta + 1) / 3);
            } else {
                for _ in 0..12 {
                    azar = azar
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1_442_695_040_888_963_407);
                    // El principio se deja: si no se reconoce, no se prueba nada.
                    let i = 16 + (azar >> 33) as usize % (malo.len() - 16);
                    malo[i] = (azar >> 25) as u8;
                }
            }
            let doc = taller.abrir(carpeta.con(&format!("{vuelta}-{nombre}"), &malo));
            // Salga lo que salga, sale: ni se cuelga ni arrastra a los demás.
            if let Ok(indice) = doc.indice().esperar() {
                for e in indice.entradas.iter().take(4) {
                    let _ = pinta(&doc, e.numero, 50, 50);
                    let _ = doc.ficha_comic(e.numero).esperar();
                }
                let _ = pinta(&doc, 0, 50, 50);
                let _ = doc.detalle(0).esperar();
            }
        }
    }
    sigue_vivo(&taller);
}

/// Todas las muestras que hay en el repositorio: imágenes, libros, hojas, comprimidos, piezas 3D, música…
fn todas_las_muestras() -> Vec<PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut hay: Vec<PathBuf> = [
        "undaload-taller",
        "undaload-etiquetas",
        "undaload-melodia",
        "undaload",
    ]
    .iter()
    .map(|c| crates.join(c).join("tests/muestras"))
    .flat_map(|c| std::fs::read_dir(&c).unwrap_or_else(|e| panic!("{}: {e}", c.display())))
    .flatten()
    .map(|e| e.path())
    .filter(|r| r.is_file())
    .collect();
    hay.sort();
    hay
}

/// Las maneras de romper un archivo. Con el mismo nombre salen siempre los mismos bytes.
fn rotas(bueno: &[u8], semilla: &str) -> [(&'static str, Vec<u8>); 5] {
    let mut azar = semilla.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |a, b| {
        (a ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    let mut hasta = |n: usize| {
        azar = azar
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (azar >> 33) as usize % n.max(1)
    };
    let mut cambiar = |desde: usize, cuantos: usize| {
        let mut malo = bueno.to_vec();
        if malo.len() > desde {
            for _ in 0..cuantos {
                let i = desde + hasta(bueno.len() - desde);
                malo[i] = hasta(256) as u8;
            }
        }
        malo
    };
    [
        ("a la mitad", bueno[..bueno.len() / 2].to_vec()),
        ("con un byte", bueno[..bueno.len().min(1)].to_vec()),
        ("vacía", Vec::new()),
        ("con mil bytes cambiados", cambiar(0, 1_000)),
        // La de antes ya ni se reconoce si es pequeña. Esta llega a quien la lee, y la entiende a medias.
        (
            "tocada por dentro",
            cambiar(64, (bueno.len() / 100).clamp(3, 1_000)),
        ),
    ]
}

/// Lo que le pide cada visor a su archivo, hasta que uno de ellos lo sabe enseñar.
fn como_un_visor(doc: &Documento, nombre: &str, carpeta: &Carpeta) {
    use undaload_taller::Mirada3d;
    if doc.cartel(nombre).esperar().is_ok() {
        let destino = File::create(carpeta.0.join("suena.wav")).expect("nuevo");
        // Una sin final no acaba nunca: se deja en cuanto se ve que anda.
        let toca = doc.tocar(nombre, 0, destino, Urgencia::Ya);
        std::thread::sleep(Duration::from_millis(20));
        drop(toca);
        // Y si al dejarla no para, esto tampoco contesta.
        let _ = doc.cartel(nombre).esperar();
        return;
    }
    if let Ok(indice) = doc.indice().esperar() {
        for e in indice.entradas.iter().take(3) {
            let _ = pinta(doc, e.numero, 60, 60);
            let _ = doc.ficha_comic(e.numero).esperar();
        }
        match indice.clase {
            Clase::Malla => {
                if doc.datos_malla().esperar().is_ok() {
                    let _ = doc
                        .pintar_malla(Mirada3d {
                            giro: 0.6,
                            alza: 0.4,
                            cerca: 1.0,
                            corre: [0.0; 2],
                            ancho: 120,
                            alto: 90,
                            alambre: false,
                            fina: false,
                        })
                        .esperar();
                }
            }
            Clase::Pdf => {
                let _ = doc.pagina_pdf(0, Urgencia::Ya).esperar();
            }
            _ => {}
        }
        let _ = doc.medidas(vec![0], Urgencia::Ya).esperar();
        let _ = pinta(doc, 0, 60, 60);
        let _ = doc.detalle(0).esperar();
    }
    let _ = doc.lectura(nombre).esperar();
    let _ = doc.cancion(Urgencia::Ya).esperar();
}

/// Ningún archivo roto cuelga un visor ni se lleva el Mac por delante: cada muestra, rota de cinco maneras, contesta
/// dentro de su tiempo y de su memoria, y el siguiente se abre igual.
fn hostil_ninguno_cuelga() {
    /// Lo que se le deja a cada archivo con todo lo que se le pide. Sin optimizar y con el Mac ocupado: lo normal son
    /// milésimas.
    const PLAZO: Duration = Duration::from_secs(20);
    const MEMORIA: u64 = 512 << 20;
    const A_LA_VEZ: usize = 4;
    let muestras = todas_las_muestras();
    assert!(muestras.len() > 120, "solo hay {}", muestras.len());
    let siguiente = std::sync::atomic::AtomicUsize::new(0);
    let peor = std::sync::Mutex::new((Duration::ZERO, String::new(), 0_u64, String::new()));
    let malos = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for hilo in 0..A_LA_VEZ {
            let (muestras, siguiente, peor, malos) = (&muestras, &siguiente, &peor, &malos);
            s.spawn(move || {
                let carpeta = Carpeta::nueva(&format!("cuelga-{hilo}"));
                let taller = con(Limites {
                    memoria: MEMORIA,
                    plazo: PLAZO,
                    ..Limites::default()
                });
                while let Some(ruta) =
                    muestras.get(siguiente.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
                    let bueno = std::fs::read(ruta).expect("muestra");
                    for (como, malo) in rotas(&bueno, &nombre) {
                        let quien = format!("{nombre} {como}");
                        let doc = taller.abrir(carpeta.con(&nombre, &malo));
                        let empieza = Instant::now();
                        como_un_visor(&doc, &nombre, &carpeta);
                        let (tarda, ocupa) = (empieza.elapsed(), taller.ocupa().unwrap_or(0));
                        drop(doc);
                        if tarda > PLAZO || ocupa > MEMORIA {
                            let que = format!("{quien}: {tarda:.1?} y {} MB", ocupa >> 20);
                            malos.lock().expect("malos").push(que);
                        }
                        let mut p = peor.lock().expect("peor");
                        if tarda > p.0 {
                            (p.0, p.1) = (tarda, quien.clone());
                        }
                        if ocupa > p.2 {
                            (p.2, p.3) = (ocupa, quien);
                        }
                    }
                }
                sigue_vivo(&taller);
            });
        }
    });
    let peor = peor.into_inner().expect("peor");
    println!(
        "    {} muestras rotas de 5 maneras: la más lenta, {} ({:.2?}); la que más ocupa, {} ({} MB)",
        muestras.len(),
        peor.1,
        peor.0,
        peor.3,
        peor.2 >> 20
    );
    let malos = malos.into_inner().expect("malos");
    assert!(malos.is_empty(), "{malos:#?}");
}

/// Lo que tiene que pasar con uno de los que se portan mal.
enum Pasa {
    /// Se ve lo que trae, con estos nombres.
    Trae(&'static [&'static str]),
    /// De sus páginas se ven justo estas.
    SeVen(&'static [bool]),
    /// Se lee como un libro.
    EsLibro,
    /// Es un PDF y se ve.
    EsPdf,
    /// No se abre, y por esto.
    No(Fallo),
    /// Da igual, si contesta: es de otro programa.
    Contesta,
}

/// Los casos difíciles que tocan a los visores, por su número. Los de sacar archivos están en `undaload-engines`
/// (`tests/comprimidos.rs`), y el orden de las páginas de un cómic (148), en el suyo.
fn hostil_los_que_se_portan_mal() {
    use Pasa::{Contesta, EsLibro, EsPdf, No, SeVen, Trae};
    use hostiles::{atomo, cifrado, epub, pdf_raro, tar, zip};
    const LETRA: &str = "http://www.idpf.org/2008/embedding";
    const CON_CLAVE: &str = "http://www.w3.org/2001/04/xmlenc#aes128-cbc";
    let leer = |nombre: &str| {
        let ruta = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/muestras");
        std::fs::read(ruta.join(nombre)).expect("muestra")
    };
    let (jpg, webp) = (leer("foto.jpg"), leer("foto.webp"));
    let tal = |nombre: &'static str, datos: &[u8]| (nombre, datos.to_vec(), datos.len() as u32, 0);
    let entero = epub("OEBPS/uno.xhtml", "uno.xhtml", &[]);
    let raro = |mas| epub("OEBPS/uno.xhtml", "uno.xhtml", &[mas]);
    let pdf = pdf_raro(&[], 0);
    let mut dentro = b"hola".to_vec();
    for _ in 0..40 {
        dentro = zip(&[("dentro.zip", dentro.clone(), dentro.len() as u32, 0)]);
    }
    let cabecera = atomo(b"ftyp", b"isom\0\0\0\0isom", 20);
    // Duración cero, con su escala y nada más.
    let mvhd = atomo(
        b"mvhd",
        &[&[0_u8; 12][..], &1000_u32.to_be_bytes(), &[0; 84]].concat(),
        108,
    );
    let moov = atomo(b"moov", &mvhd, 116);
    let datos = atomo(b"mdat", &[7; 4000], 4008);
    let ebml = b"\x1a\x45\xdf\xa3\x8b\x42\x82\x88matroska".to_vec();
    let casos: Vec<(u16, &str, Vec<u8>, Pasa)> = vec![
        (
            117,
            "a.zip",
            zip(&[tal("café.txt", b"hola")]),
            Trae(&["café.txt"]),
        ),
        (
            119,
            "a.zip",
            zip_con(&[b"caf\xe9\xff.txt", b"buena.txt"], 0x08),
            Trae(&["\u{fffd}1", "buena.txt"]),
        ),
        (
            // El nombre acaba donde está el cero, y no se confunde con el de al lado.
            121,
            "a.zip",
            zip_con(&[b"a\0b.txt", b"buena.txt"], 0),
            Trae(&["a", "buena.txt"]),
        ),
        (
            124,
            "a.tar",
            tar(&[
                ("dir", b'2', "../../fuera", b""),
                ("duro.txt", b'1', "../../destino", b""),
                ("dir/resultado.txt", b'0', "", b"hola"),
            ]),
            Trae(&["dir/resultado.txt"]),
        ),
        (
            129,
            "a.cbz",
            zip(&[("1.jpg", jpg.clone(), 0xffff_fff0, 0), tal("2.jpg", &jpg)]),
            SeVen(&[false, true]),
        ),
        (132, "a.zip", dentro, Trae(&["dentro.zip"])),
        (
            134,
            "a.mp4",
            [&cabecera[..], &datos, &moov].concat(),
            Contesta,
        ),
        (
            135,
            "a.mp4",
            [&cabecera[..], &moov, &datos].concat(),
            Contesta,
        ),
        (
            136,
            "a.mp4",
            [&cabecera[..], &datos, &moov[..40]].concat(),
            Contesta,
        ),
        (
            137,
            "a.mkv",
            [
                &ebml[..],
                b"\x18\x53\x80\x67\x01\0\0\0\0\x10\0\0",
                &[0; 300],
            ]
            .concat(),
            Contesta,
        ),
        (
            138,
            "a.mkv",
            [
                &ebml[..],
                b"\x18\x53\x80\x67\x01\xff\xff\xff\xff\xff\xff\xfe",
                &[1; 60],
            ]
            .concat(),
            Contesta,
        ),
        (
            139,
            "a.mp3",
            [&[0xff_u8, 0xfb, 0x90, 0x64][..], &[0; 500]].concat(),
            Contesta,
        ),
        (141, "a.pdf", pdf_raro(&[], 7), EsPdf),
        (
            142,
            "falta.pdf",
            pdf_raro(&[(1, "<</Type/Pages/Kids[9 0 R]/Count 1>>")], 0),
            No(Fallo::Danado),
        ),
        (
            142,
            "circular.pdf",
            pdf_raro(&[(1, "<</Type/Pages/Kids[2 0 R]/Count 1>>")], 0),
            No(Fallo::Danado),
        ),
        (
            143,
            "a.epub",
            raro(cifrado(LETRA, "../../../../etc/hosts")),
            EsLibro,
        ),
        (
            143,
            "fuera.epub",
            epub("OEBPS/uno.xhtml", "../../../../etc/hosts", &[]),
            No(Fallo::Vacio),
        ),
        (
            143,
            "drm.epub",
            raro(cifrado(CON_CLAVE, "OEBPS/uno.xhtml")),
            No(Fallo::ConDrm),
        ),
        (
            144,
            "a.epub",
            raro(cifrado(LETRA, "OEBPS/%2e%2e/%2e%2e/%2e%2e/etc/hosts")),
            EsLibro,
        ),
        (145, "a.epub", raro(cifrado(LETRA, "/etc/hosts")), EsLibro),
        (
            146,
            "a.cbz",
            zip(&[tal("pagina.jpg", &webp)]),
            SeVen(&[true]),
        ),
        (
            147,
            "a.cbz",
            zip(&[
                tal("1.jpg", &jpg),
                tal("2.jpg", b"\xff\xd8nada"),
                tal("3.jpg", &jpg),
            ]),
            SeVen(&[true, false, true]),
        ),
        (149, "libro.pdf", entero.clone(), EsLibro),
        (149, "papel.epub", pdf.clone(), EsPdf),
        (
            150,
            "a.epub",
            entero[..entero.len() / 2].to_vec(),
            No(Fallo::Danado),
        ),
        (
            150,
            "a.pdf",
            pdf[..pdf.len() / 2].to_vec(),
            No(Fallo::Danado),
        ),
    ];
    let taller = taller();
    let carpeta = Carpeta::nueva("portan-mal");
    for (n, nombre, bytes, pasa) in casos {
        let doc = taller.abrir(carpeta.con(nombre, &bytes));
        let empieza = Instant::now();
        let indice = doc.indice().esperar();
        match pasa {
            Trae(esperado) => {
                let hay = indice.unwrap_or_else(|e| panic!("{n} {nombre}: {e}"));
                let hay: Vec<&str> = hay.entradas.iter().map(|e| e.nombre.as_str()).collect();
                assert_eq!(hay, esperado, "{n} {nombre}");
            }
            SeVen(cuales) => {
                let hay = indice.unwrap_or_else(|e| panic!("{n} {nombre}: {e}"));
                let ven: Vec<bool> = (hay.entradas.iter())
                    .map(|e| pinta(&doc, e.numero, 40, 40).is_ok())
                    .collect();
                assert_eq!(ven, cuales, "{n} {nombre}");
            }
            EsLibro => {
                let l = doc.lectura(nombre).esperar();
                let libro = matches!(l, Ok(undaload_taller::lectura::Lectura::Libro(_)));
                assert!(libro, "{n} {nombre}");
            }
            EsPdf => {
                let hay = indice.unwrap_or_else(|e| panic!("{n} {nombre}: {e}"));
                assert_eq!((hay.clase, hay.paginas), (Clase::Pdf, 1), "{n} {nombre}");
                let l = pinta(&doc, 0, 30, 40).unwrap_or_else(|e| panic!("{n} {nombre}: {e}"));
                let [rojo, verde, azul, _] = punto(&l, 15, 20);
                assert!(
                    rojo > 200 && verde < 80 && azul < 80,
                    "{n} {nombre}: se ve la página"
                );
            }
            No(por) => {
                let dice = doc.lectura(nombre).esperar().map(drop);
                assert_eq!(dice, Err(por), "{n} {nombre}");
            }
            Contesta => como_un_visor(&doc, nombre, &carpeta),
        }
        let tarda = empieza.elapsed();
        assert!(tarda < Duration::from_secs(20), "{n} {nombre}: {tarda:?}");
    }
    sigue_vivo(&taller);
}

fn hostil_memoria_y_tiempo() {
    let carpeta = Carpeta::nueva("topes");
    // Le cabe el proceso, pero no una imagen de cien megas.
    let estrecho = con(Limites {
        memoria: 60 << 20,
        ..Limites::default()
    });
    let doc = estrecho.abrir(carpeta.con("a.tiff", &hostiles::bmp(9000, 9000)));
    let g = Guardar {
        pagina: 0,
        cuadro: 0,
        zona: [0.0, 0.0, 1.0, 1.0],
        retoque: Retoque::default(),
        giro: 0,
        espejo: false,
        formato: Formato::Png,
        calidad: 1.0,
        lado: None,
    };
    let nuevo = File::create_new(carpeta.0.join("a.png")).expect("nuevo");
    assert_eq!(
        doc.guardar(g, nuevo).esperar().unwrap_err(),
        Fallo::Demasiado
    );
    sigue_vivo(&estrecho);

    let con_prisa = con(Limites {
        plazo: Duration::from_millis(1),
        ..Limites::default()
    });
    let doc = con_prisa.abrir(carpeta.con("b.bmp", &hostiles::bmp(9000, 9000)));
    let nuevo = File::create_new(carpeta.0.join("b.png")).expect("nuevo");
    let empieza = Instant::now();
    assert_eq!(doc.guardar(g, nuevo).esperar().unwrap_err(), Fallo::Tarda);
    assert!(empieza.elapsed() < Duration::from_secs(3));
}

fn rapidez() {
    let taller = taller();
    let carpeta = Carpeta::nueva("rapidez");
    let empieza = Instant::now();
    let doc = taller.abrir(muestra("comic.cbz"));
    let pagina = una_pagina(&doc);
    println!("  arrancar y leer el índice: {:.1?}", empieza.elapsed());
    let empieza = Instant::now();
    pinta(&doc, pagina, 1400, 2000).expect("pinta");
    println!("  una página a 1400×2000: {:.1?}", empieza.elapsed());
    let doc = taller.abrir(carpeta.con("a.bmp", &hostiles::bmp(16_000, 12_500)));
    let empieza = Instant::now();
    pinta(&doc, 0, 1600, 1250).expect("pinta");
    println!("  200 megapíxeles encajados: {:.1?}", empieza.elapsed());
    let cerca = |x: f64| Pintar {
        zona: [x, 0.4, 0.1, 0.1],
        ..Pintar::entera(0, 1600, 1250)
    };
    for x in [0.4, 0.45] {
        let empieza = Instant::now();
        doc.pintar(cerca(x), Urgencia::Ya).esperar().expect("pinta");
        println!("  un trozo suyo al 100 %: {:.1?}", empieza.elapsed());
    }
    println!("  ocupa {} MB", taller.ocupa().unwrap_or(0) >> 20);
}
