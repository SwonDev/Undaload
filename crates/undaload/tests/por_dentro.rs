//! Buscar por lo que dicen los libros y documentos, con el taller de verdad: se leen solos, se encuentran por una
//! frase y se abren por donde está. Lo roto no estorba a los demás.

use undaload_encierro as _;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use rune::{Env, TextEdit};
use undaload_engines::store::{Marca, Raiz};
use undaload_engines::taller::Lanzador;
use undaload_ui::biblioteca::{self, Sitio, obrero, textos};
use undaload_ui::visor::documento::de_fuera;

const CONTENEDOR: &str = r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="libro.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
const PAQUETE: &str = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>El faro</dc:title></metadata><manifest><item id="a" href="uno.xhtml" media-type="application/xhtml+xml"/><item id="b" href="dos.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#;

fn epub(base: &Path, nombre: &str) {
    let origen = base.with_extension("origen");
    std::fs::create_dir_all(origen.join("META-INF")).unwrap();
    let pagina = |t: &str| format!("<html><body><p>{t}</p></body></html>");
    for (ruta, dice) in [
        ("mimetype", "application/epub+zip".to_owned()),
        ("META-INF/container.xml", CONTENEDOR.to_owned()),
        ("libro.opf", PAQUETE.to_owned()),
        (
            "uno.xhtml",
            pagina("El farero subía cada tarde los escalones."),
        ),
        (
            "dos.xhtml",
            pagina("La marea fue borrando las huellas de la playa."),
        ),
    ] {
        std::fs::write(origen.join(ruta), dice).unwrap();
    }
    let hecho = origen.join("hecho.zip");
    let fin = Command::new("tar")
        .args(["-a", "-c", "-f"])
        .arg(&hecho)
        .args([
            "mimetype",
            "META-INF",
            "libro.opf",
            "uno.xhtml",
            "dos.xhtml",
        ])
        .current_dir(&origen)
        .status()
        .unwrap();
    assert!(fin.success());
    std::fs::rename(hecho, base.join(nombre)).unwrap();
    std::fs::remove_dir_all(&origen).unwrap();
}

/// Un PDF con una frase en cada página.
fn pdf(frases: &[&str]) -> Vec<u8> {
    let mut objetos = vec![
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        format!(
            "<</Type/Pages/Count {}/Kids[{}]>>",
            frases.len(),
            (0..frases.len())
                .map(|i| format!("{} 0 R ", 4 + 2 * i))
                .collect::<String>()
        ),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_owned(),
    ];
    for (i, frase) in frases.iter().enumerate() {
        objetos.push(format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 400 300]/Resources<</Font<</F 3 0 R>>>>/Contents {} 0 R>>",
            5 + 2 * i
        ));
        let dibujo = format!("BT /F 14 Tf 20 200 Td ({frase}) Tj ET");
        objetos.push(format!(
            "<</Length {}>>stream\n{dibujo}\nendstream",
            dibujo.len()
        ));
    }
    let mut salida = "%PDF-1.4\n".to_owned();
    let mut sitios = Vec::new();
    for (i, o) in objetos.iter().enumerate() {
        sitios.push(salida.len());
        salida.push_str(&format!("{} 0 obj\n{o}\nendobj\n", i + 1));
    }
    let tabla = salida.len();
    salida.push_str(&format!(
        "xref\n0 {}\n0000000000 65535 f \n",
        objetos.len() + 1
    ));
    for s in sitios {
        salida.push_str(&format!("{s:010} 00000 n \n"));
    }
    salida.push_str(&format!(
        "trailer<</Size {}/Root 1 0 R>>\nstartxref\n{tabla}\n%%EOF",
        objetos.len() + 1
    ));
    salida.into_bytes()
}

#[test]
fn se_encuentra_un_libro_y_un_pdf_por_lo_que_dicen() {
    let base = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("undaload-por-dentro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    epub(&base, "El faro.epub");
    let paginas = ["Portada del acta", "Cuadro de mareas del puerto", "Ruegos"];
    std::fs::write(base.join("Acta.pdf"), pdf(&paginas)).unwrap();
    std::fs::write(base.join("Roto.pdf"), b"%PDF-1.4 y nada mas").unwrap();
    std::fs::write(base.join("Notas.txt"), "Comprar pintura para la barca").unwrap();

    let app = undaload_ui::app_aislada();
    let mut rt = app.headless_runtime((1120.0, 740.0), Env::default());
    let raiz = Raiz {
        ruta: base.clone(),
        aviso: None,
    };
    rt.update(move |s, _| {
        s.foco = None;
        let taller = Lanzador {
            programa: PathBuf::from(env!("CARGO_BIN_EXE_undaload-headless")),
        };
        s.visor.lanzador = Some(taller.clone());
        s.biblioteca.miniaturas.lanzador = Some(taller);
        s.entorno.motores().store().poner_raiz(&raiz, 1).unwrap();
        obrero::empezar(s);
        biblioteca::ir(s, Sitio::Todo);
    });
    let mut buscar = |frase: &str, espera: &str| -> (i64, u32) {
        let limite = Instant::now() + Duration::from_secs(40);
        loop {
            // El índice crece mientras se lee: se vuelve a preguntar.
            rt.update(|s, tx| {
                for t in ["", frase] {
                    s.biblioteca.buscar = TextEdit::new(t);
                    biblioteca::buscado(s);
                }
                tx.request_poll();
            });
            for _ in 0..10 {
                rt.frame(0.02);
                std::thread::sleep(Duration::from_millis(10));
            }
            let hay: Vec<(String, i64, u32)> = textos::a_la_vista(&rt.state)
                .iter()
                .map(|(f, h)| {
                    let nombre = f.e.ruta.file_name().unwrap().to_string_lossy().into_owned();
                    (nombre, h.elemento, h.sitio)
                })
                .collect();
            if let [(nombre, id, sitio)] = hay.as_slice()
                && nombre == espera
            {
                return (*id, *sitio);
            }
            assert!(Instant::now() < limite, "«{frase}»: {hay:?}");
        }
    };
    assert_eq!(buscar("huellas de la playa", "El faro.epub").1, 1);
    assert_eq!(buscar("pintura barca", "Notas.txt").1, 0);
    let (id, pagina) = buscar("cuadro de mareas", "Acta.pdf");
    assert_eq!(pagina, 1);

    // Se abre por esa página, con lo buscado puesto en su buscador.
    rt.update(move |s, tx| textos::abrir(s, id, pagina, tx));
    let limite = Instant::now() + Duration::from_secs(30);
    let dicho = "Está una vez";
    while !rt
        .elements()
        .iter()
        .any(|e| format!("{e:?}").contains(dicho))
    {
        assert!(
            Instant::now() < limite,
            "no se abre buscándolo: {:?}",
            rt.state.aviso
        );
        rt.update(|_, tx| tx.request_poll());
        rt.frame(0.05);
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::remove_dir_all(&base).unwrap();
}

/// El asistente lee un libro y un PDF sin abrirlos, dice de dónde sale cada cosa y no cuenta lo que falta por leer.
#[test]
fn el_asistente_lee_dentro_y_solo_hasta_donde_se_va() {
    let base = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("undaload-de-fuera-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    epub(&base, "El faro.epub");
    let paginas = ["Portada del acta", "Cuadro de mareas del puerto", "Ruegos"];
    std::fs::write(base.join("Acta.pdf"), pdf(&paginas)).unwrap();
    std::fs::write(base.join("Roto.pdf"), b"%PDF-1.4 y nada mas").unwrap();
    let hilos = tokio::runtime::Runtime::new().unwrap();
    let sacar = |nombre: &str, marca: Option<Marca>| {
        let pedido = de_fuera::Pedido {
            ruta: base.join(nombre),
            que: "¿Qué pasó con las huellas?".to_owned(),
            marca,
            para_seguir: None,
            lanzador: Some(Lanzador {
                programa: PathBuf::from(env!("CARGO_BIN_EXE_undaload-headless")),
            }),
        };
        hilos.block_on(de_fuera::sacar(
            pedido,
            None::<std::future::Ready<Vec<String>>>,
        ))
    };
    let dice = |nombre: &str, marca| sacar(nombre, marca).unwrap().seguido(8_000);

    let entero = dice("El faro.epub", None);
    assert!(entero.contains("subía cada tarde") && entero.contains("borrando las huellas"));
    // Va por el segundo capítulo, sin haber leído nada de él.
    let en_el_segundo = |parte| {
        Some(Marca {
            parte,
            de: 1_000,
            donde: "1/0/0".to_owned(),
        })
    };
    let leido = dice("El faro.epub", en_el_segundo(400));
    assert!(
        leido.contains("subía cada tarde") && !leido.contains("huellas"),
        "{leido}"
    );
    // Acabado, ya no hay nada que callar.
    assert!(dice("El faro.epub", en_el_segundo(999)).contains("huellas"));

    let acta = dice("Acta.pdf", None);
    assert!(acta.contains("[página 2] Cuadro de mareas"), "{acta}");
    assert!(sacar("Roto.pdf", None).is_err());
    std::fs::remove_dir_all(&base).unwrap();
}

/// Una foto y un vídeo dicen cuándo se hicieron, y de la foto se sabe qué se ve.
#[test]
fn de_las_fotos_se_sabe_que_se_ve() {
    let muestras = Path::new(env!("CARGO_MANIFEST_DIR")).join("../undaload-taller/tests/muestras");
    let base = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("undaload-fotos-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    for (de, a) in [("foto.jpg", "Una.jpg"), ("foto.heic", "Dos.heic")] {
        std::fs::copy(muestras.join(de), base.join(a)).unwrap();
    }
    std::fs::write(base.join("Rota.jpg"), [0xff, 0xd8, 0xff, 0x00]).unwrap();
    let app = undaload_ui::app_aislada();
    let mut rt = app.headless_runtime((1120.0, 740.0), Env::default());
    let raiz = Raiz {
        ruta: base.clone(),
        aviso: None,
    };
    rt.update(move |s, _| {
        s.foco = None;
        s.biblioteca.miniaturas.lanzador = Some(Lanzador {
            programa: PathBuf::from(env!("CARGO_BIN_EXE_undaload-headless")),
        });
        s.entorno.motores().store().poner_raiz(&raiz, 1).unwrap();
        obrero::empezar(s);
        biblioteca::ir(s, Sitio::Todo);
    });
    let limite = Instant::now() + Duration::from_secs(60);
    loop {
        rt.update(|_, tx| tx.request_poll());
        rt.frame(0.02);
        let fichas = &rt.state.biblioteca.fichas;
        if fichas.len() == 3 && fichas.iter().all(|f| f.l.dice.is_some()) {
            for f in fichas.iter() {
                println!("{:?}: {:?}", f.e.ruta.file_name(), f.l.dice);
            }
            break;
        }
        assert!(Instant::now() < limite, "no se miran: {}", fichas.len());
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::remove_dir_all(&base).unwrap();
}
