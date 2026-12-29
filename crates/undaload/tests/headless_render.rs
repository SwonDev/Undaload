//! Test de render headless (docs/arquitectura.md, «Verificación»): el binario `undaload-headless`
//! produce un PNG y un volcado JSON del árbol de elementos con los nodos esperados.

use undaload_encierro as _;

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

/// Scratch fuera del worktree; el test lo borra en el teardown.
fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("undaload-headless-test-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn render_headless_produce_png_y_arbol_de_elementos() {
    let dir = scratch();
    let snap = dir.join("undaload.png");
    let tree = dir.join("tree.json");

    let out = Command::new(env!("CARGO_BIN_EXE_undaload-headless"))
        .args([
            "--snap",
            snap.to_str().unwrap(),
            "--tree",
            tree.to_str().unwrap(),
            "--scale",
            "1",
        ])
        .output()
        .unwrap();

    assert!(
        out.status.success(),
        "el render headless termina bien: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let png_len = std::fs::metadata(&snap).unwrap().len();
    assert!(png_len > 0, "--snap produce un PNG no vacío");
    let png = std::fs::read(&snap).unwrap();
    assert_eq!(&png[..8], &PNG_MAGIC, "el PNG empieza con la firma mágica");

    let json = std::fs::read_to_string(&tree).unwrap();
    for key in ["undaload", "secciones", "consulta", "boton-buscar"] {
        assert!(json.contains(key), "el árbol contiene el nodo «{}»", key);
    }

    std::fs::remove_dir_all(&dir).ok();
}

/// Lo que la app de capturas no sabe hacer sin ventana no arranca: a quien usa el Mac le salía una, con los botones de
/// macOS y los dibujados.
#[test]
fn sin_nada_que_capturar_sale_con_error_y_sin_ventana() {
    for pedido in [
        &[][..],
        &["--scene", "resultados"],
        &["--taller"],
        &["--taller", "mucha"],
        &["--inspect-socket", "/tmp/undaload-no-se-abre"],
        &["--playground"],
        &["--snapp", "a.png"],
    ] {
        let mut app = Command::new(env!("CARGO_BIN_EXE_undaload-headless"))
            .args(pedido)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // Si un día abriera una, se cierra enseguida en vez de quedarse delante.
        let limite = Instant::now() + Duration::from_secs(20);
        let salida = loop {
            if let Some(salida) = app.try_wait().unwrap() {
                break Some(salida);
            }
            if Instant::now() > limite {
                app.kill().ok();
                app.wait().ok();
                break None;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut dicho = String::new();
        std::io::Read::read_to_string(&mut app.stderr.take().unwrap(), &mut dicho).unwrap();
        assert_eq!(
            salida.and_then(|s| s.code()),
            Some(2),
            "{pedido:?}: {dicho}"
        );
        assert!(!dicho.trim().is_empty(), "{pedido:?} no dice por qué");
    }
}
