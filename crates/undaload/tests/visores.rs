//! El lector de cómics y el visor de imágenes de verdad: la interfaz sin ventana, y el taller en su proceso
//! encerrado, que es el programa de la app.

use undaload_encierro as _;

#[allow(dead_code)]
#[path = "../../undaload-taller/tests/hostiles/mod.rs"]
mod hostiles;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rune::rune_a11y::Toggled;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use undaload_engines::taller::Lanzador;
use undaload_ui::state::State;
use undaload_ui::visor::{self, Cosa};

const VENTANA: (f32, f32) = (1120.0, 740.0);

struct Banco {
    rt: Runtime<State>,
    base: PathBuf,
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// Una página en blanco con dos viñetas, una encima de otra: 24 bits por punto, de abajo arriba.
fn pagina(ancho: u32, alto: u32) -> Vec<u8> {
    let mut bmp = hostiles::bmp(ancho, alto);
    let fila = (ancho as usize * 3).next_multiple_of(4);
    for y in 0..alto as usize {
        for x in 0..ancho as usize {
            let (u, v) = (x as f32 / ancho as f32, y as f32 / alto as f32);
            let dentro = (0.06..0.94).contains(&u)
                && ((0.05..0.47).contains(&v) || (0.53..0.95).contains(&v));
            let gris = if dentro { 60 } else { 250 };
            let i = 54 + y * fila + x * 3;
            bmp[i..i + 3].fill(gris);
        }
    }
    bmp
}

fn comic(paginas: usize, ficha: Option<&str>) -> Vec<u8> {
    let nombres: Vec<String> = (1..=paginas).map(|i| format!("Número/{i}.bmp")).collect();
    let (una, doble) = (pagina(400, 600), pagina(900, 600));
    let mut cosas: Vec<_> = nombres
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let datos = if i == 6 { &doble } else { &una };
            (n.as_str(), datos.clone(), datos.len() as u32, 0)
        })
        .collect();
    if let Some(f) = ficha {
        let datos = f.as_bytes().to_vec();
        cosas.push(("ComicInfo.xml", datos.clone(), datos.len() as u32, 0));
    }
    hostiles::zip(&cosas)
}

impl Banco {
    fn nuevo(que: &str, archivos: &[(&str, Vec<u8>)]) -> Self {
        let base =
            std::env::temp_dir().join(format!("undaload-visores-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        for (nombre, datos) in archivos {
            std::fs::write(base.join(nombre), datos).expect("archivo");
        }
        let app = undaload_ui::app_aislada();
        let mut rt = app.headless_runtime(VENTANA, Env::default());
        rt.update(|s, _| {
            s.foco = None;
            s.visor.lanzador = Some(Lanzador {
                programa: env!("CARGO_BIN_EXE_undaload").into(),
            });
        });
        rt.frame(0.1);
        Self { rt, base }
    }

    fn abrir(&mut self, nombre: &str) {
        let ruta = self.base.join(nombre);
        self.rt
            .update(move |s, tx| visor::abrir(s, Cosa::Suya(&ruta), tx));
        self.hasta("se ve", |b| b.rt.state.visor.listo() && b.abierto());
    }

    fn abierto(&self) -> bool {
        self.rt.state.visor.abierto.is_some()
    }

    fn vuelta(&mut self) {
        self.rt.update(|_, tx| tx.request_poll());
        self.rt.frame(0.02);
    }

    fn hasta(&mut self, que: &str, vale: impl Fn(&mut Self) -> bool) {
        let limite = Instant::now() + Duration::from_secs(15);
        loop {
            self.vuelta();
            if vale(self) {
                return;
            }
            if Instant::now() > limite {
                let dicho = self.dicho();
                panic!("no llega «{que}»: {:?} {dicho:?}", self.rt.state.aviso);
            }
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    fn tecla(&mut self, key: Key, mayuscula: bool) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods {
                shift: mayuscula,
                ..Mods::default()
            },
        });
        self.vuelta();
    }

    fn letra(&mut self, l: &str) {
        self.tecla(Key::Text(l.to_owned()), false);
    }

    /// Todo lo que se lee o dice un lector de pantalla.
    fn dicho(&mut self) -> Vec<String> {
        let elementos = self.rt.elements();
        elementos
            .iter()
            .flat_map(|e| [e.label.clone(), e.text.clone()])
            .flatten()
            .collect()
    }

    fn dice(&mut self, que: &str) -> bool {
        self.dicho().iter().any(|d| d.contains(que))
    }

    fn espera_que_diga(&mut self, que: &str) {
        self.hasta(que, |b| b.dice(que));
    }
}

#[test]
fn un_comic_se_lee_de_punta_a_punta_y_se_sigue_por_donde_se_iba() {
    let ficha = "<ComicInfo><Title>La vuelta</Title><Series>Faros</Series></ComicInfo>";
    let mut b = Banco::nuevo(
        "comic",
        &[
            ("Faros 01.cbz", comic(9, Some(ficha))),
            ("Faros 02.cbz", comic(3, None)),
        ],
    );
    b.abrir("Faros 01.cbz");
    assert!(b.dice("Página 1 de 9"), "{:?}", b.dicho());

    b.tecla(Key::Right, false);
    b.espera_que_diga("Página 2 de 9");
    b.letra(" ");
    b.espera_que_diga("Página 3 de 9");
    b.tecla(Key::Text(" ".to_owned()), true);
    b.espera_que_diga("Página 2 de 9");

    // De dos en dos: la portada va sola y la séptima, que ya es doble, también.
    b.letra("d");
    b.espera_que_diga("Páginas 2–3 de 9");
    b.tecla(Key::Right, false);
    b.espera_que_diga("Páginas 4–5 de 9");
    b.tecla(Key::Right, false);
    b.espera_que_diga("Página 6 de 9");
    b.tecla(Key::Right, false);
    b.espera_que_diga("Página 7 de 9");

    // De viñeta en viñeta: cada página tiene dos.
    b.tecla(Key::Home, false);
    b.letra("g");
    b.espera_que_diga("Viñeta 1 de 2 · Página 1 de 9");
    b.tecla(Key::Right, false);
    b.espera_que_diga("Viñeta 2 de 2 · Página 1 de 9");
    b.tecla(Key::Right, false);
    b.espera_que_diga("Viñeta 1 de 2 · Página 2 de 9");
    b.tecla(Key::Left, false);
    b.espera_que_diga("Viñeta 2 de 2 · Página 1 de 9");
    b.letra("g");

    // La ficha, una marca, y seguir donde estaba al volver a abrirlo.
    b.letra("i");
    b.espera_que_diga("La vuelta");
    b.tecla(Key::Escape, false);
    b.tecla(Key::Right, false);
    b.tecla(Key::Right, false);
    b.espera_que_diga("Página 3 de 9");
    b.letra("b");
    b.espera_que_diga("Página 3 marcada");
    b.tecla(Key::Escape, false);
    assert!(!b.abierto());
    b.abrir("Faros 01.cbz");
    b.espera_que_diga("Página 3 de 9");
    b.espera_que_diga("Quitar la marca de esta página");

    // Al acabar se ofrece el siguiente, y no salta solo.
    b.tecla(Key::End, false);
    b.espera_que_diga("Página 9 de 9");
    b.tecla(Key::Right, false);
    b.espera_que_diga("Has llegado al final");
    assert!(b.dice("Faros 02"));
    b.letra("n");
    b.espera_que_diga("Página 1 de 3");
}

#[test]
fn un_manga_se_lee_al_reves_y_una_tira_de_arriba_abajo() {
    let ficha = "<ComicInfo><Manga>YesAndRightToLeft</Manga></ComicInfo>";
    let mut b = Banco::nuevo("manga", &[("Mareas 1.cbz", comic(12, Some(ficha)))]);
    b.abrir("Mareas 1.cbz");
    let x = std::cell::Cell::new(300.0);
    b.hasta("de derecha a izquierda", |b| {
        // Sin mover el puntero los controles se apartan, y entonces no se leen.
        x.set(700.0 - x.get());
        b.rt.pointer_move(x.get(), 300.0);
        let arbol = b.rt.accessibility_tree();
        arbol.nodes.iter().any(|(_, n)| {
            n.label() == Some("Leer de derecha a izquierda") && n.toggled() == Some(Toggled::True)
        })
    });
    b.tecla(Key::Left, false);
    b.espera_que_diga("Página 2 de 12");
    b.tecla(Key::Right, false);
    b.espera_que_diga("Página 1 de 12");
    b.letra("t");
    b.espera_que_diga("Tira vertical");
    for _ in 0..30 {
        b.tecla(Key::PageDown, false);
        for _ in 0..20 {
            b.vuelta();
        }
        if b.dice("Has llegado al final") {
            break;
        }
    }
    assert!(b.dice("Has llegado al final"), "{:?}", b.dicho());
    // Se recuerda para la serie.
    b.tecla(Key::Escape, false);
    b.tecla(Key::Escape, false);
    assert!(!b.abierto());
}

#[test]
fn una_pagina_rota_no_impide_leer_las_demas_y_un_comic_roto_lo_dice() {
    let mut roto = comic(4, None);
    // La cabecera de la segunda página.
    let segunda = roto
        .windows(13)
        .position(|v| v == "Número/2.bmp".as_bytes())
        .expect("segunda");
    roto[segunda + 13..segunda + 60].fill(0);
    let mut b = Banco::nuevo(
        "roto",
        &[
            ("a.cbz", roto),
            ("b.cbz", b"PK\x03\x04 esto no sigue".to_vec()),
            (
                "c.cbz",
                hostiles::zip(&[("leeme.txt", b"hola".to_vec(), 4, 0)]),
            ),
        ],
    );
    b.abrir("a.cbz");
    b.tecla(Key::Right, false);
    b.espera_que_diga("No se puede ver");
    b.tecla(Key::Right, false);
    b.espera_que_diga("Página 3 de 4");
    b.tecla(Key::Escape, false);

    // El segundo empieza como un ZIP y se corta: se dice eso, que tiene arreglo volviéndolo a bajar, y no que está dañado.
    for (nombre, dice) in [
        ("b.cbz", "le falta el final"),
        ("c.cbz", "no trae ninguna página"),
    ] {
        b.abrir(nombre);
        b.espera_que_diga(dice);
        b.tecla(Key::Escape, false);
        assert!(!b.abierto(), "{nombre}");
    }
}

#[test]
fn una_carpeta_de_fotos_se_recorre_se_gira_y_se_lee_como_comic() {
    let muestras = Path::new(env!("CARGO_MANIFEST_DIR")).join("../undaload-taller/tests/muestras");
    let de = |n: &str| std::fs::read(muestras.join(n)).expect(n);
    let mut b = Banco::nuevo(
        "fotos",
        &[
            ("1.jpg", de("foto.jpg")),
            ("2.jxl", de("foto.jxl")),
            ("3.gif", de("anima.gif")),
            ("10.heic", de("foto.heic")),
        ],
    );
    b.abrir("2.jxl");
    b.espera_que_diga("2 de 4 · 160 × 120");
    b.letra("r");
    b.espera_que_diga("160 × 120");
    b.letra("i");
    b.espera_que_diga("JPEG XL");
    b.tecla(Key::Escape, false);
    b.tecla(Key::Right, false);
    b.espera_que_diga("3 de 4 · 40 × 30");
    // Se mueve sola, y se para.
    b.espera_que_diga("Parar (espacio)");
    b.letra(" ");
    b.espera_que_diga("Mover (espacio)");
    b.tecla(Key::Right, false);
    b.espera_que_diga("4 de 4");
    b.tecla(Key::Right, false);
    b.espera_que_diga("Es la última");
    b.letra("c");
    b.espera_que_diga("Cuánto se ve de cada una");
    b.tecla(Key::Escape, false);
    b.letra("x");
    b.espera_que_diga("Mover el recorte");
    b.tecla(Key::Escape, false);
    // Suprimir la manda a la Papelera, y se ve la de al lado.
    b.tecla(Key::Backspace, false);
    b.espera_que_diga("3 de 3");
    assert!(!b.base.join("10.heic").exists());

    b.letra("i");
    b.espera_que_diga("Leer esta carpeta como un cómic");
    b.rt.update(|_, tx| tx.scroll_into_view("leer-como-comic"));
    for _ in 0..40 {
        b.vuelta();
    }
    b.rt.click("leer-como-comic");
    b.espera_que_diga("Página 3 de 3");
}

#[test]
fn una_carpeta_leida_como_comic_sigue_por_donde_se_iba() {
    let muestras = Path::new(env!("CARGO_MANIFEST_DIR")).join("../undaload-taller/tests/muestras");
    let de = |n: &str| std::fs::read(muestras.join(n)).expect(n);
    let mut b = Banco::nuevo(
        "carpeta",
        &[
            ("1.jpg", de("foto.jpg")),
            ("2.png", de("foto.png")),
            ("3.webp", de("foto.webp")),
            ("4.heic", de("foto.heic")),
        ],
    );
    let leer = |b: &mut Banco| {
        b.abrir("1.jpg");
        b.letra("i");
        b.espera_que_diga("Leer esta carpeta como un cómic");
        b.rt.click("leer-como-comic");
    };
    leer(&mut b);
    b.espera_que_diga("Página 1 de 4");
    b.tecla(Key::Right, false);
    b.tecla(Key::Right, false);
    b.espera_que_diga("Página 3 de 4");
    b.hasta("listo", |b| b.rt.state.visor.listo());
    b.letra("n");
    b.espera_que_diga("No tienes el siguiente");
    b.tecla(Key::Escape, false);
    assert!(!b.abierto());
    leer(&mut b);
    b.espera_que_diga("Página 3 de 4");
}

/// Con la página ya preparada, pasarla cabe en un fotograma.
#[test]
fn pasar_de_pagina_cabe_en_un_fotograma() {
    let mut b = Banco::nuevo("rapido", &[("Faros 1.cbz", comic(40, None))]);
    b.abrir("Faros 1.cbz");
    for _ in 0..40 {
        b.vuelta();
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut tardan = Vec::new();
    for _ in 0..20 {
        let empieza = Instant::now();
        b.rt.key(KeyEvent {
            key: Key::Right,
            mods: Mods::default(),
        });
        b.rt.frame(0.016);
        tardan.push(empieza.elapsed());
        // Lo que se tarda en leer una página da de sobra para preparar la siguiente.
        for _ in 0..20 {
            b.vuelta();
            std::thread::sleep(Duration::from_millis(3));
        }
        assert!(b.rt.state.visor.listo());
    }
    tardan.sort();
    println!(
        "pasar de página: {:?} de media, {:?} la peor",
        tardan[10], tardan[19]
    );
    // Sin optimizar, que es como se compilan las pruebas, va varias veces más lento.
    let tope = if cfg!(debug_assertions) { 60 } else { 16 };
    assert!(tardan[10] < Duration::from_millis(tope), "{tardan:?}");
}
