//! Lo que comparten las pruebas en vivo del reproductor: dos tráileres libres de Blender.

use std::path::{Path, PathBuf};

const BLENDER: &str = "https://download.blender.org/durian/trailer/";
pub const MKV: &str = "Sintel_Trailer.720p.DivX_Plus_HD.mkv";
pub const MP4: &str = "sintel_trailer-720p.mp4";

/// Baja un archivo o hace fallar la prueba.
pub fn bajar(url: &str, destino: &Path) {
    let fin = std::process::Command::new("/usr/bin/curl")
        .args(["-sfL", "-o"])
        .arg(destino)
        .arg(url)
        .status()
        .expect("curl");
    assert!(fin.success(), "no se pudo bajar {url}");
}

/// Carpeta de trabajo; se borra al final si es temporal.
pub struct Datos(pub PathBuf, bool);

impl Datos {
    pub fn preparar() -> Self {
        let (carpeta, temporal) = std::env::var_os("UNDALOAD_PRUEBA_DATOS").map_or_else(
            || {
                let nombre = format!("undaload-reproductor-{}", std::process::id());
                (std::env::temp_dir().join(nombre), true)
            },
            |d| (PathBuf::from(d), false),
        );
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        for nombre in [MKV, MP4] {
            let destino = carpeta.join(nombre);
            if !destino.exists() {
                bajar(&format!("{BLENDER}{nombre}"), &destino);
            }
        }
        Self(carpeta, temporal)
    }
}

impl Drop for Datos {
    fn drop(&mut self) {
        if self.1 {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
