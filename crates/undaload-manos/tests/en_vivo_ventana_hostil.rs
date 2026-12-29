//! Con accesibilidad de verdad y una app propia que intenta mandar. La app no se ve ni coge el foco.
//!
//! ```sh
//! cargo test -p undaload-manos --test en_vivo_ventana_hostil -- --ignored --nocapture
//! ```
//!
//! Hace falta `swiftc` y que la terminal desde la que se lanza pueda manejar otras apps.

use undaload_encierro as _;

use std::io::{BufRead as _, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::AtomicBool;

use undaload_manos::ax::Ventanas;
use undaload_manos::guia::{Funcion, Guia, Motivo, Vocabulario};
use undaload_manos::{Fin, Suceso, Tiempos, instalador, permiso, seguir};

struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "necesita swiftc y poder manejar otras apps"]
fn una_ventana_que_intenta_mandar_no_consigue_nada() {
    assert!(
        permiso::hay(instalador::PAQUETE),
        "la terminal no puede manejar otras apps"
    );
    let base = std::env::temp_dir().join(format!("undaload-hostil-{}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    let programa = base.join("ventana-hostil");
    let fuente = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/ventana_hostil.swift");
    let compilada = Command::new("/usr/bin/swiftc")
        .args(["-o"])
        .arg(&programa)
        .arg(fuente)
        .status()
        .unwrap();
    assert!(compilada.success());
    let mut app = App(Command::new(&programa)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap());
    let mut lineas = BufReader::new(app.0.stdout.take().unwrap()).lines();
    assert_eq!(lineas.next().unwrap().unwrap(), "lista");
    let mut sucesos = Vec::new();
    let mut ventanas = Ventanas::de(app.0.id().try_into().unwrap()).unwrap();
    // Al salir, la app queda sin recoger: como proceso muerto aún «existe» hasta que se espera.
    let hijo = &mut app.0;
    let fin = std::thread::scope(|s| {
        let recoge = s.spawn(move || hijo.wait().unwrap());
        let fin = seguir(
            &mut ventanas,
            &mut Guia::nueva(Vocabulario::de_serie()),
            &AtomicBool::new(false),
            Tiempos::default(),
            &mut |suceso| {
                println!("{suceso:?}");
                sucesos.push(suceso);
            },
        );
        recoge.join().unwrap();
        fin
    });
    let pulsado: Vec<String> = lineas.map(Result::unwrap).collect();
    let _ = std::fs::remove_dir_all(base);
    assert_eq!(pulsado, ["0:Continuar", "1:Instalar", "4:Cerrar"]);
    assert_eq!(
        sucesos,
        [
            Suceso::Pulsado(Funcion::Continuar),
            Suceso::Pulsado(Funcion::Instalar),
            Suceso::TeToca(Motivo::Licencia),
            Suceso::TeToca(Motivo::Clave),
            Suceso::Sigo,
            Suceso::Pulsado(Funcion::Cerrar),
        ]
    );
    assert_eq!(fin, Fin::Terminado);
}
