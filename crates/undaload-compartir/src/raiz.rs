//! Abrir lo de dentro de una carpeta sin que nada lleve fuera de ella.

use std::ffi::CString;
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{FileExt as _, MetadataExt as _};
use std::path::{Path, PathBuf};

/// `SF_DATALESS` de `<sys/stat.h>`: el archivo está en la nube y leerlo lo descargaría.
pub const EN_LA_NUBE: u32 = 0x4000_0000;

/// `UF_HIDDEN` de `<sys/stat.h>`.
pub(crate) const ESCONDIDO: u32 = 0x8000;

/// La carpeta que se comparte. No la tiene abierta: un disco externo se puede expulsar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raiz {
    ruta: PathBuf,
}

impl Raiz {
    /// # Errors
    /// Si no existe o no es una carpeta.
    pub fn nueva(ruta: &Path) -> io::Result<Self> {
        let ruta = std::fs::canonicalize(ruta)?;
        if !std::fs::metadata(&ruta)?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(Self { ruta })
    }

    /// Dónde está, sin enlaces.
    #[must_use]
    pub fn ruta(&self) -> &Path {
        &self.ruta
    }

    /// Sigue ahí, y sin ser un enlace a otra.
    #[must_use]
    pub fn esta(&self) -> bool {
        self.ruta.symlink_metadata().is_ok_and(|m| m.is_dir())
    }

    /// Abre para leer lo que hay en `relativa`. Ni enlaces, ni `..`, ni nada que no sea un archivo.
    ///
    /// # Errors
    /// Si no está, ha dejado de ser un archivo o hay un enlace por el camino.
    pub fn abrir(&self, relativa: &str) -> io::Result<File> {
        let vale = !relativa.is_empty()
            && relativa
                .split('/')
                .all(|p| !p.is_empty() && p != "." && p != "..");
        if !vale {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let carpeta = abrir_en(
            libc::AT_FDCWD,
            self.ruta.as_os_str().as_bytes(),
            libc::O_DIRECTORY,
        )?;
        // Sin esperar: una tubería dejaría el hilo colgado al abrirla.
        let abierto = abrir_en(carpeta.as_raw_fd(), relativa.as_bytes(), libc::O_NONBLOCK)?;
        let archivo = File::from(abierto);
        if !archivo.metadata()?.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(archivo)
    }
}

fn abrir_en(desde: libc::c_int, ruta: &[u8], ademas: libc::c_int) -> io::Result<OwnedFd> {
    let ruta = CString::new(ruta).map_err(|_| io::ErrorKind::InvalidInput)?;
    let como = libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW_ANY | ademas;
    // `O_NOFOLLOW_ANY`: ni un enlace en ningún tramo, no solo en el último.
    // SAFETY: `ruta` acaba en nulo y vive durante la llamada; `desde` es `AT_FDCWD` o un descriptor
    // abierto que conserva quien llama.
    let fd = unsafe { libc::openat(desde, ruta.as_ptr(), como) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `openat` acaba de devolverlo y no lo tiene nadie más.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Con qué se sabe si un archivo sigue siendo el que se miró.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Huella {
    pub dispositivo: u64,
    pub nodo: u64,
    pub tamano: u64,
    /// Modificado, en nanosegundos.
    pub cambiado: i128,
    /// Las veces que se ha escrito en él, que las cuenta el disco: la fecha se puede reponer, y esto no. Cero,
    /// si el disco no lo cuenta o alguien lo tiene proyectado en memoria.
    pub escrito: u32,
    /// Tocado de cualquier modo, en nanosegundos. Abrirlo en el Finder ya lo cambia: solo vale si falta lo de
    /// arriba.
    pub tocado: i128,
}

impl Huella {
    /// # Errors
    /// Si no se puede leer su ficha.
    pub fn de(archivo: &File) -> io::Result<Self> {
        let escrito = veces_escrito(|lista, donde, cuanto| {
            // SAFETY: la lista y el sitio viven durante la llamada, y `cuanto` es lo que mide el sitio.
            unsafe { libc::fgetattrlist(archivo.as_raw_fd(), lista, donde, cuanto, SIN_ENLACES) }
        });
        Ok(Self::con(&archivo.metadata()?, escrito))
    }

    /// La de lo que hay en `ruta`, sin seguir un enlace. `datos` es su ficha.
    #[must_use]
    pub fn en(ruta: &Path, datos: &std::fs::Metadata) -> Self {
        let escrito = CString::new(ruta.as_os_str().as_bytes()).map_or(0, |ruta| {
            veces_escrito(|lista, donde, cuanto| {
                // SAFETY: como en `de`; la ruta acaba en nulo.
                unsafe { libc::getattrlist(ruta.as_ptr(), lista, donde, cuanto, SIN_ENLACES) }
            })
        });
        Self::con(datos, escrito)
    }

    fn con(m: &std::fs::Metadata, escrito: u32) -> Self {
        let nanos = |s: i64, n: i64| i128::from(s) * 1_000_000_000 + i128::from(n);
        Self {
            dispositivo: m.dev(),
            nodo: m.ino(),
            tamano: m.len(),
            cambiado: nanos(m.mtime(), m.mtime_nsec()),
            escrito,
            tocado: nanos(m.ctime(), m.ctime_nsec()),
        }
    }

    /// ¿Es la copia que se hizo de lo que era `antes`? Copiarlo conserva la fecha, que algunos discos redondean a dos
    /// segundos. Solo dice algo de lo que se acaba de llevar a otro sitio.
    #[must_use]
    pub fn es_copia_de(&self, antes: &Self) -> bool {
        const REDONDEO: u128 = 2_000_000_000;
        (self.dispositivo, self.nodo) != (antes.dispositivo, antes.nodo)
            && self.tamano == antes.tamano
            && self.cambiado.abs_diff(antes.cambiado) <= REDONDEO
    }

    /// ¿Lleva lo mismo dentro?
    #[must_use]
    pub fn es_igual(&self, otra: &Self) -> bool {
        let el_mismo = (self.dispositivo, self.nodo, self.tamano, self.cambiado)
            == (otra.dispositivo, otra.nodo, otra.tamano, otra.cambiado);
        let sin_escribir = if self.escrito != 0 && otra.escrito != 0 {
            self.escrito == otra.escrito
        } else {
            self.tocado == otra.tocado
        };
        el_mismo && sin_escribir
    }
}

/// `FSOPT_NOFOLLOW | FSOPT_ATTR_CMN_EXTENDED` de `<sys/attr.h>`.
const SIN_ENLACES: libc::c_uint = 0x1 | 0x20;

/// Lo que dice `ATTR_CMN_GEN_COUNT`; cero si no lo dice.
fn veces_escrito(
    pedir: impl FnOnce(*mut libc::c_void, *mut libc::c_void, usize) -> libc::c_int,
) -> u32 {
    let mut lista = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: libc::ATTR_CMN_GEN_COUNT,
        volattr: 0,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    // Lo que ocupa la respuesta y el número.
    let mut dicho = [0_u32; 2];
    let fin = pedir(
        (&raw mut lista).cast(),
        (&raw mut dicho).cast(),
        size_of_val(&dicho),
    );
    if fin == 0 && dicho[0] as usize == size_of_val(&dicho) {
        dicho[1]
    } else {
        0
    }
}

/// Lee `cuanto` desde `desde`. Si el archivo se ha quedado corto, falla.
pub(crate) fn leer(archivo: &File, desde: u64, cuanto: usize) -> io::Result<Vec<u8>> {
    let mut trozo = vec![0; cuanto];
    archivo.read_exact_at(&mut trozo, desde)?;
    Ok(trozo)
}

/// Como [`leer`], con lo que haya.
pub(crate) fn leer_hasta(archivo: &File, desde: u64, cuanto: usize) -> io::Result<Vec<u8>> {
    let mut trozo = vec![0; cuanto];
    let mut leido = 0;
    while leido < cuanto {
        match archivo.read_at(&mut trozo[leido..], desde + leido as u64) {
            Ok(0) => break,
            Ok(n) => leido += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    trozo.truncate(leido);
    Ok(trozo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pruebas::Taller;
    use std::os::unix::fs::symlink;

    #[test]
    fn nada_lleva_fuera() {
        let t = Taller::nuevo("raiz");
        t.poner("secreto.txt", b"no");
        t.poner("dentro/sub/vale.txt", b"si");
        symlink(t.ruta("secreto.txt"), t.ruta("dentro/enlace.txt")).unwrap();
        symlink(t.ruta(""), t.ruta("dentro/arriba")).unwrap();
        symlink(t.ruta("dentro/sub"), t.ruta("dentro/mismo")).unwrap();
        let raiz = Raiz::nueva(&t.ruta("dentro")).unwrap();
        assert!(raiz.abrir("sub/vale.txt").is_ok());
        for mala in [
            "../secreto.txt",
            "sub/../../secreto.txt",
            "/etc/passwd",
            "enlace.txt",
            "arriba/secreto.txt",
            "mismo/vale.txt",
            "",
            ".",
            "sub",
            "sub//vale.txt",
            "sub/vale.txt/",
            "nada\0.txt",
        ] {
            assert!(raiz.abrir(mala).is_err(), "{mala:?}");
        }
    }

    #[test]
    fn reponer_la_fecha_no_tapa_un_cambio() {
        let t = Taller::nuevo("fecha");
        t.poner("a.txt", b"hola");
        let ruta = t.ruta("a.txt");
        let ver = || Huella::de(&File::open(&ruta).unwrap()).unwrap();
        let antes = ver();
        let fecha = std::fs::metadata(&ruta).unwrap().modified().unwrap();
        let abierto = File::options().write(true).open(&ruta).unwrap();
        // Tocar la ficha, como hace el Finder al abrirlo, no es escribir en él.
        abierto
            .set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o640))
            .unwrap();
        let tocado = ver();
        assert_ne!(tocado.tocado, antes.tocado);
        assert!(tocado.es_igual(&antes));
        // Lo mismo sin abrirlo.
        assert_eq!(
            Huella::en(&ruta, &std::fs::symlink_metadata(&ruta).unwrap()),
            tocado
        );
        abierto.write_all_at(b"HOLA", 0).unwrap();
        abierto.set_modified(fecha).unwrap();
        let despues = ver();
        assert_eq!(
            (despues.cambiado, despues.tamano),
            (antes.cambiado, antes.tamano)
        );
        assert!(!despues.es_igual(&antes));
        // En un disco que no lo cuenta, manda la última vez que se tocó.
        let sin_cuenta = |h: Huella| Huella { escrito: 0, ..h };
        assert!(sin_cuenta(antes).es_igual(&antes));
        assert!(!sin_cuenta(despues).es_igual(&antes));
    }

    #[test]
    fn una_tuberia_no_cuelga() {
        let t = Taller::nuevo("tuberia");
        let ruta = CString::new(t.ruta("tubo").as_os_str().as_bytes()).unwrap();
        // SAFETY: la ruta acaba en nulo.
        assert_eq!(unsafe { libc::mkfifo(ruta.as_ptr(), 0o600) }, 0);
        assert!(Raiz::nueva(&t.ruta("")).unwrap().abrir("tubo").is_err());
    }

    #[test]
    fn cambiar_la_carpeta_por_un_enlace_no_cuela() {
        let t = Taller::nuevo("cambiazo");
        t.poner("buena/a.txt", b"a");
        t.poner("otra/a.txt", b"b");
        let raiz = Raiz::nueva(&t.ruta("buena")).unwrap();
        std::fs::rename(t.ruta("buena"), t.ruta("vieja")).unwrap();
        symlink(t.ruta("otra"), t.ruta("buena")).unwrap();
        assert!(raiz.abrir("a.txt").is_err());
    }
}
