//! Con el Instalador de macOS de verdad y un paquete propio que no instala nada. **Abre una ventana** y
//! llega hasta que macOS pide la contraseña; ahí lo cierra sin escribirla.
//!
//! ```sh
//! cargo test -p undaload-manos --test en_vivo_instalador -- --ignored --nocapture
//! ```

use undaload_encierro as _;

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use undaload_manos::guia::{Funcion, Guia, Motivo};
use undaload_manos::recibos::Instalado;
use undaload_manos::{Fin, Suceso, Tiempos, ax, instalador, permiso, seguir};

#[test]
#[ignore = "abre una ventana del Instalador y hace que macOS pida la contraseña"]
fn sigue_los_pasos_hasta_la_contrasena() {
    assert!(
        permiso::hay(instalador::PAQUETE),
        "la terminal no puede manejar otras apps"
    );
    let base = std::env::temp_dir().join(format!("undaload-pkg-{}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    let pkg = base.join("Prueba de Undaload.pkg");
    let hecho = Command::new("/usr/bin/pkgbuild")
        .args([
            "--quiet",
            "--nopayload",
            "--identifier",
            "org.undaload.prueba",
        ])
        .arg(&pkg)
        .status()
        .unwrap();
    assert!(hecho.success());
    let abierto = instalador::abrir(&pkg, false).unwrap();
    let alto = AtomicBool::new(false);
    let mut sucesos = Vec::new();
    let fin = seguir(
        &mut ax::Ventanas::de(abierto.pid).unwrap(),
        &mut Guia::nueva(instalador::vocabulario()),
        &alto,
        Tiempos::default(),
        &mut |s| {
            println!("{s:?}");
            sucesos.push(s);
            if matches!(s, Suceso::TeToca(_)) {
                alto.store(true, Ordering::Release);
            }
        },
    );
    // Solo el que ha abierto esta prueba, por su número.
    let _ = Command::new("/bin/kill")
        .arg(abierto.pid.to_string())
        .status();
    let _ = std::fs::remove_dir_all(base);
    assert_eq!(fin, Fin::Parado);
    assert_eq!(
        sucesos,
        [
            Suceso::Pulsado(Funcion::Continuar),
            Suceso::Pulsado(Funcion::Instalar),
            Suceso::TeToca(Motivo::Clave),
        ]
    );
    // El de la prueba no lleva archivos: puede no dejar recibo.
    assert_eq!(abierto.instalado(), Instalado::NoSeSabe);
}
