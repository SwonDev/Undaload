//! Enlaza el puente con WidgetKit (`macos/puente`), si quien compila lo ha preparado: `scripts/bundle.sh`. Sin él, la app hace todo lo demás.

use std::env;

const DONDE: &str = "UNDALOAD_PUENTE";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed={DONDE}");
    println!("cargo::rustc-check-cfg=cfg(con_puente)");
    // La primera carpeta es la del puente; las demás, donde están las bibliotecas de Swift con las que se enlaza.
    let Some(carpetas) = env::var_os(DONDE).filter(|c| !c.is_empty()) else {
        return;
    };
    for carpeta in env::split_paths(&carpetas) {
        println!("cargo::rustc-link-search=native={}", carpeta.display());
    }
    println!("cargo::rustc-link-lib=static=UndaloadPuente");
    println!("cargo::rustc-cfg=con_puente");
}
