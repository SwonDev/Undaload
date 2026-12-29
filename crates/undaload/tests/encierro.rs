//! El encierro es de las pruebas y del visor sin ventana: la app sale a Internet, y no puede llevarlo.

use undaload_encierro as _;

/// Quien lo nombra tiene su propia temporal, sin hacer nada más.
#[test]
fn cada_ejecutable_de_pruebas_tiene_su_temporal() {
    let temporal = std::env::temp_dir();
    let nombre = temporal.file_name().expect("nombre").to_string_lossy();
    assert!(nombre.starts_with("undaload-p"), "{nombre}");
}

/// Ni lo que corta la red ni lo que recoge la temporal, que borra carpetas.
#[test]
fn la_app_no_lleva_el_encierro() {
    let lleva = |ruta: &str| {
        let suyo = std::fs::read(ruta).expect("compilado");
        [
            "undaload-encierro va dentro",
            "UNDALOAD_CONSERVAR",
            "undaload-p[0-9]",
        ]
        .map(|marca| suyo.windows(marca.len()).any(|t| t == marca.as_bytes()))
    };
    assert_eq!(lleva(env!("CARGO_BIN_EXE_undaload")), [false; 3]);
    assert_eq!(
        lleva(env!("CARGO_BIN_EXE_undaload-headless")),
        [true; 3],
        "así se ve que se mira bien"
    );
}
