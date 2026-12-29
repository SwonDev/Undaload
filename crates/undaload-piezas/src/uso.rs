//! Si algún programa tiene abierto algo de una pieza: su ejecutable, una biblioteca o un archivo.

use std::io::{BufRead as _, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

/// ¿La está usando algún programa? Si no se puede saber, se da por usada: esperar no estropea nada.
#[must_use]
pub fn en_uso(sitio: &Path) -> bool {
    // El núcleo dice las rutas sin enlaces.
    let Ok(sitio) = sitio.canonicalize() else {
        return false;
    };
    let hijo = Command::new("/usr/sbin/lsof")
        .args(["-w", "-n", "-P", "-l", "-F", "n"])
        // Sin esto escribe las tildes de las rutas en clave.
        .env("LC_ALL", "en_US.UTF-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut hijo) = hijo else {
        return true;
    };
    let Some(salida) = hijo.stdout.take() else {
        return true;
    };
    let mut alguna = false;
    let mut usada = false;
    for linea in BufReader::new(salida).split(b'\n').map_while(Result::ok) {
        let Some(ruta) = linea.strip_prefix(b"n") else {
            continue;
        };
        alguna = true;
        if Path::new(&*String::from_utf8_lossy(ruta)).starts_with(&sitio) {
            usada = true;
            break;
        }
    }
    let _ = hijo.kill();
    let _ = hijo.wait();
    // Siempre hay algo abierto en un Mac: si no dice nada, es que no ha podido mirar.
    usada || !alguna
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_nota_el_programa_en_marcha_y_cuando_acaba() {
        let dir = std::env::temp_dir().join(format!("undaload piezas ñ {}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("carpeta");
        let programa = dir.join("dormir");
        std::fs::copy("/bin/sleep", &programa).expect("copia");
        assert!(!en_uso(&dir), "nadie la usa todavía");
        let mut hijo = Command::new(&programa).arg("30").spawn().expect("arranca");
        // Con el Mac muy cargado tarda en llegar a abrir lo suyo.
        let limite = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !en_uso(&dir) {
            assert!(std::time::Instant::now() < limite, "no se nota");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(!en_uso(&dir.with_extension("otra")), "la de al lado, no");
        hijo.kill().expect("parar");
        hijo.wait().expect("fin");
        assert!(!en_uso(&dir));
        std::fs::remove_dir_all(dir).expect("limpio");
    }
}
