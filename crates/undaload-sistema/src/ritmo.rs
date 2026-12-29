//! Lo deprisa que este Mac lee del disco y mueve la memoria, medido en un par de segundos. Sirve para saber, antes de descargar un
//! modelo que lee parte de sí mismo del disco, si va a ir bien.

use std::fs::File;
use std::io::{self, Write as _};
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MIB: usize = 1 << 20;
/// Lo que ocupa el archivo de prueba, y lo que se lee cada vez: más o menos un experto.
const ARCHIVO_MIB: usize = 512;
const TROZO: usize = MIB;
/// Lecturas a la vez, y copias a la vez.
const HILOS: usize = 4;
const LEYENDO: Duration = Duration::from_millis(1_200);
const COPIANDO: Duration = Duration::from_millis(400);
/// Lo que copia cada hilo de una vez: no cabe en ninguna caché.
const COPIA: usize = 64 * MIB;
/// macOS solo lee sin pasar por su caché si el destino está alineado.
const PAGINA: usize = 16 * 1024;

/// En MiB por segundo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ritmo {
    /// Leyendo del disco trozos sueltos, varios a la vez.
    pub disco: f64,
    /// Copiando de un sitio a otro de la memoria.
    pub memoria: f64,
}

impl Ritmo {
    /// Lo mide en el disco donde está `carpeta`, con un archivo suyo que quita al acabar. Tarda unos dos segundos.
    ///
    /// # Errors
    /// Si no se puede escribir ahí o leer lo escrito.
    pub fn medir(carpeta: &Path) -> io::Result<Self> {
        Ok(Self {
            disco: disco(carpeta)?,
            memoria: memoria(),
        })
    }
}

/// Se borra al soltarlo, también si algo falla a mitad.
struct DePaso(PathBuf);

impl Drop for DePaso {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn sin_cache(archivo: &File) -> io::Result<()> {
    // SAFETY: el descriptor es de un archivo abierto que sigue vivo durante la llamada.
    let fin = unsafe { libc::fcntl(archivo.as_raw_fd(), libc::F_NOCACHE, 1) };
    if fin == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn disco(carpeta: &Path) -> io::Result<f64> {
    std::fs::create_dir_all(carpeta)?;
    let suyo = DePaso(carpeta.join(format!("ritmo-{}.tmp", std::process::id())));
    let mut archivo = File::options()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&suyo.0)?;
    sin_cache(&archivo)?;
    let bloque: Vec<u8> = (0..4 * MIB).map(|i| (i % 251) as u8).collect();
    for _ in 0..ARCHIVO_MIB / 4 {
        archivo.write_all(&bloque)?;
    }
    archivo.sync_all()?;
    let (inicio, archivo) = (Instant::now(), &archivo);
    let leidos: io::Result<Vec<usize>> = std::thread::scope(|s| {
        let hilos: Vec<_> = (0..HILOS)
            .map(|h| s.spawn(move || a_saltos(archivo, h, inicio)))
            .collect();
        hilos
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err(io::ErrorKind::Other.into()))
            })
            .collect()
    });
    let mib = leidos?.into_iter().sum::<usize>() * TROZO / MIB;
    Ok(mib as f64 / inicio.elapsed().as_secs_f64())
}

/// Cuántos trozos lee un hilo, cada uno lejos del anterior.
fn a_saltos(archivo: &File, hilo: usize, inicio: Instant) -> io::Result<usize> {
    let mut sitio = vec![0_u8; TROZO + PAGINA];
    let desde = sitio.as_ptr().align_offset(PAGINA);
    let destino = &mut sitio[desde..desde + TROZO];
    let trozos = ARCHIVO_MIB * MIB / TROZO;
    let mut cuantos = 0;
    while inicio.elapsed() < LEYENDO {
        // 197 no comparte divisores con los trozos que hay: los recorre todos antes de repetir.
        let cual = (hilo * trozos / HILOS + cuantos * 197) % trozos;
        archivo.read_exact_at(destino, (cual * TROZO) as u64)?;
        cuantos += 1;
    }
    Ok(cuantos)
}

fn memoria() -> f64 {
    let inicio = Instant::now();
    let copias: usize = std::thread::scope(|s| {
        let hilos: Vec<_> = (0..HILOS).map(|_| s.spawn(copiar)).collect();
        hilos.into_iter().filter_map(|h| h.join().ok()).sum()
    });
    (copias * COPIA / MIB) as f64 / inicio.elapsed().as_secs_f64()
}

fn copiar() -> usize {
    let (origen, mut destino) = (vec![1_u8; COPIA], vec![0_u8; COPIA]);
    let (inicio, mut veces) = (Instant::now(), 0);
    while inicio.elapsed() < COPIANDO {
        destino.copy_from_slice(std::hint::black_box(&origen));
        std::hint::black_box(&destino);
        veces += 1;
    }
    veces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_mide_en_un_momento_y_no_deja_nada() {
        let carpeta = std::env::temp_dir().join(format!("undaload-ritmo-{}", std::process::id()));
        let r = Ritmo::medir(&carpeta).expect("se mide");
        assert!(r.disco > 50.0 && r.memoria > 500.0, "{r:?}");
        assert_eq!(std::fs::read_dir(&carpeta).expect("está").count(), 0);
        std::fs::remove_dir_all(carpeta).expect("limpio");
    }

    #[test]
    fn donde_no_se_puede_escribir_lo_dice() {
        assert!(Ritmo::medir(Path::new("/System/undaload")).is_err());
    }
}
