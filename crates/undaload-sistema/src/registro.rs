//! Lo que va escribiendo un programa que tiene en marcha la app, con tope: un error que se repite durante días llenaría
//! el disco. Al pasarse se queda el final, que es lo que se lee.

use std::fs::{File, OpenOptions};
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::Duration;

/// Lo que puede ocupar. Entre dos miradas puede pasarse un momento.
const TOPE: u64 = 4 * 1024 * 1024;
/// Cada cuánto se mira. Quien arranca estos programas ya los mira al mismo ritmo.
const CADA: Duration = Duration::from_secs(1);
/// Lo que se lee, y lo que se queda al recortar.
const FINAL: u64 = 256 * 1024;

/// El registro de un programa. Se vigila mientras exista esto.
#[derive(Debug)]
pub struct Registro {
    ruta: PathBuf,
    /// El hilo que lo mira acaba al soltarla.
    _vive: Arc<()>,
}

impl Registro {
    /// Lo empieza vacío. El archivo es para la salida del programa.
    ///
    /// # Errors
    /// Si no se puede escribir ahí.
    pub fn nuevo(ruta: &Path) -> std::io::Result<(Self, File)> {
        Self::con(ruta, TOPE, CADA)
    }

    /// Con otro tope y otro ritmo, para las pruebas.
    ///
    /// # Errors
    /// Si no se puede escribir ahí.
    #[doc(hidden)]
    pub fn con(ruta: &Path, tope: u64, cada: Duration) -> std::io::Result<(Self, File)> {
        // Para añadir: quien escribe por su posición dejaría un hueco delante después de cada recorte.
        let abrir = || {
            let mut como = OpenOptions::new();
            como.create(true).read(true).append(true).open(ruta)
        };
        let archivo = abrir()?;
        archivo.set_len(0)?;
        // Otro, y no una copia: las copias comparten por dónde van, y lo que escriba el programa movería la lectura.
        let mira = abrir()?;
        let vive = Arc::new(());
        let suyo = Arc::downgrade(&vive);
        std::thread::Builder::new()
            .name("registro".to_owned())
            .spawn(move || vigilar(&mira, &suyo, tope, cada))?;
        let registro = Self {
            ruta: ruta.to_owned(),
            _vive: vive,
        };
        Ok((registro, archivo))
    }

    /// Lo último que ha escrito, por líneas enteras.
    #[must_use]
    pub fn ultimo(&self) -> String {
        let leer = || ultimo_de(&File::open(&self.ruta)?, FINAL);
        String::from_utf8_lossy(&leer().unwrap_or_default()).into_owned()
    }
}

fn vigilar(archivo: &File, vive: &Weak<()>, tope: u64, cada: Duration) {
    let mut pausa = cada;
    while vive.strong_count() > 0 {
        std::thread::sleep(pausa);
        let pasado = archivo.metadata().is_ok_and(|m| m.len() > tope);
        // A quien escribe sin parar se le mira más a menudo.
        pausa = if pasado { cada / 20 } else { cada };
        if pasado && recortar(archivo, FINAL.min(tope / 2)).is_err() {
            // Sin poder guardar el final, lo que importa es el sitio.
            let _ = archivo.set_len(0);
        }
    }
}

/// Deja solo el final. Lo que se escriba entre leerlo y vaciarlo se pierde.
fn recortar(mut archivo: &File, cuanto: u64) -> std::io::Result<()> {
    let queda = ultimo_de(archivo, cuanto)?;
    archivo.set_len(0)?;
    archivo.write_all(&queda)
}

fn ultimo_de(mut archivo: &File, cuanto: u64) -> std::io::Result<Vec<u8>> {
    let mide = archivo.metadata()?.len();
    let desde = mide.saturating_sub(cuanto);
    archivo.seek(SeekFrom::Start(desde))?;
    let mut leido = Vec::new();
    archivo.take(cuanto).read_to_end(&mut leido)?;
    // La primera ha quedado partida.
    if desde > 0
        && let Some(fin) = leido.iter().position(|b| *b == b'\n')
    {
        leido.drain(..=fin);
    }
    Ok(leido)
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};
    use std::time::Instant;

    use super::*;

    fn ruta(que: &str) -> PathBuf {
        std::env::temp_dir().join(format!("undaload-registro-{que}-{}", std::process::id()))
    }

    /// Un motor de mentira que repite el mismo error: el archivo no crece con él, no quedan huecos y se lee lo último.
    #[test]
    fn quien_escribe_sin_parar_no_pasa_del_tope() {
        const TOPE: u64 = 64 * 1024;
        const LINEAS: usize = 60_000;
        let ruta = ruta("sin-parar");
        std::fs::write(&ruta, "lo de la otra vez\n").expect("escribe");
        let (registro, salida) =
            Registro::con(&ruta, TOPE, Duration::from_millis(5)).expect("se abre");
        let guion = format!(
            "i=0; while [ $i -lt {LINEAS} ]; do i=$((i + 1)); echo \"error que se repite, vez $i\"; done"
        );
        let mut motor = Command::new("/bin/sh")
            .args(["-c", &guion])
            .stdin(Stdio::null())
            .stdout(salida.try_clone().expect("otra"))
            .stderr(salida.try_clone().expect("otra"))
            .spawn()
            .expect("arranca");
        assert!(motor.wait().expect("acaba").success());
        let mide = || std::fs::metadata(&ruta).expect("está").len();
        let limite = Instant::now() + Duration::from_secs(10);
        while mide() > TOPE && Instant::now() < limite {
            std::thread::sleep(Duration::from_millis(5));
        }
        // Por si está a mitad del último recorte.
        std::thread::sleep(Duration::from_millis(100));
        (&salida).write_all(b"la ultima\n").expect("escribe");
        // Ha escrito casi dos megas.
        assert!(mide() <= TOPE, "ocupa {}", mide());
        let queda = std::fs::read_to_string(&ruta).expect("es texto");
        assert!(!queda.contains('\0'), "ha quedado un hueco");
        assert!(
            queda.starts_with("error que se repite, vez "),
            "{queda:.60}"
        );
        assert!(registro.ultimo().ends_with("la ultima\n"));
        std::fs::remove_file(ruta).expect("limpio");
    }

    #[test]
    fn se_lee_solo_el_final_y_por_lineas_enteras() {
        let ruta = ruta("final");
        let (registro, mut salida) = Registro::nuevo(&ruta).expect("se abre");
        assert_eq!(registro.ultimo(), "");
        salida.write_all(b"una\ndos\n").expect("escribe");
        assert_eq!(registro.ultimo(), "una\ndos\n");
        let mucho = "relleno\n".repeat(60_000);
        salida.write_all(mucho.as_bytes()).expect("escribe");
        salida.write_all(b"la ultima\n").expect("escribe");
        let dicho = registro.ultimo();
        assert!(dicho.len() as u64 <= FINAL && dicho.ends_with("la ultima\n"));
        assert!(dicho.starts_with("relleno\n"));
        std::fs::remove_file(ruta).expect("limpio");
    }
}
