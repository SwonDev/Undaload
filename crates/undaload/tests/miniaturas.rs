//! Las miniaturas de la Biblioteca con el taller de verdad: el proceso encerrado abre lo que se está viendo, y
//! lo que no se puede leer se queda con su dibujo sin llevarse a las demás.

use undaload_encierro as _;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rune::Env;
use undaload_engines::store::Raiz;
use undaload_engines::taller::Lanzador;
use undaload_ui::biblioteca::{self, Sitio, obrero};

#[test]
fn se_ven_las_fotos_los_comics_y_los_pdf_y_lo_roto_no_molesta() {
    let muestras = Path::new(env!("CARGO_MANIFEST_DIR")).join("../undaload-taller/tests/muestras");
    let base = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("undaload-miniaturas-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    for (de, a) in [
        ("foto.heic", "faro.heic"),
        ("foto.jpg", "playa.jpg"),
        ("comic.cbz", "Revista #1.cbz"),
        ("dos.pdf", "acta.pdf"),
    ] {
        std::fs::copy(muestras.join(de), base.join(a)).unwrap();
    }
    std::fs::write(base.join("rota.jpg"), [0xff, 0xd8, 0xff, 0x00, 0x13]).unwrap();
    // Uno que dice medir lo que no cabe.
    std::fs::write(
        base.join("enorme.bmp"),
        [b"BM".as_slice(), &[0xff; 52]].concat(),
    )
    .unwrap();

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
    let limite = Instant::now() + Duration::from_secs(40);
    let nombres = |s: &undaload_ui::state::State| -> Vec<String> {
        let b = &s.biblioteca;
        let mut hay: Vec<String> = b
            .fichas
            .iter()
            .filter(|f| b.miniaturas.de(f).is_some())
            .map(|f| f.e.ruta.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        hay.sort();
        hay
    };
    let esperadas = ["Revista #1.cbz", "acta.pdf", "faro.heic", "playa.jpg"];
    while nombres(&rt.state) != esperadas {
        assert!(
            Instant::now() < limite,
            "faltan: hay {:?} de {}",
            nombres(&rt.state),
            rt.state.biblioteca.fichas.len()
        );
        rt.update(|_, tx| tx.request_poll());
        rt.frame(0.02);
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::remove_dir_all(&base).unwrap();
}
