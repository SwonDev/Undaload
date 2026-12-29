//! Abrir algo de una carpeta con la seguridad de que es de esa carpeta. Entre mirar una ruta y abrirla
//! alguien puede poner en su sitio un enlace a otro: aquí la comprobación la hace el sistema al abrir,
//! y desde entonces se trabaja con lo abierto, no con la ruta.

use std::ffi::CString;
use std::fs::File;
use std::os::fd::AsRawFd as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Component, Path, PathBuf};

use crate::Result;

/// La ruta de verdad de lo que se ha elegido, que no puede ser un enlace. Las carpetas de por encima sí:
/// `/tmp` lo es.
///
/// # Errors
/// Si no está o es un enlace.
pub(crate) fn raiz(elegida: &Path) -> Result<PathBuf> {
    if elegida.symlink_metadata()?.is_symlink() {
        return Err(ES_UN_ENLACE.into());
    }
    Ok(elegida.canonicalize()?)
}

/// Abre para leer un archivo o una carpeta que está en `raiz` o debajo, sin pasar por ningún enlace.
/// `raiz` es una ruta de verdad, como la que da [`raiz()`].
///
/// # Errors
/// Si se sale de `raiz`, hay un enlace en el camino o no se puede leer.
pub(crate) fn abrir(raiz: &Path, ruta: &Path) -> Result<File> {
    let suya = ruta.starts_with(raiz) && !ruta.components().any(|c| c == Component::ParentDir);
    if !suya {
        return Err("está fuera de la carpeta elegida".into());
    }
    // Sin esperar: una tubería con nombre de vídeo dejaría esto parado para siempre.
    let abierto = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK)
        .open(ruta)
        .map_err(|e| {
            if e.raw_os_error() == Some(libc::ELOOP) {
                ES_UN_ENLACE.to_owned()
            } else {
                crate::fallos::causa(&e)
            }
        })?;
    let datos = abierto.metadata()?;
    if !datos.is_file() && !datos.is_dir() {
        return Err("no es un archivo".into());
    }
    Ok(abierto)
}

/// Abre para leer un archivo o una carpeta que no puede ser un enlace.
///
/// # Errors
/// Como [`abrir`].
pub(crate) fn abrir_suelto(ruta: &Path) -> Result<File> {
    let ruta = std::path::absolute(ruta)?;
    let carpeta = ruta.parent().ok_or("no tiene carpeta")?.canonicalize()?;
    let nombre = ruta.file_name().ok_or("no tiene nombre")?;
    abrir(&carpeta, &carpeta.join(nombre))
}

const ES_UN_ENLACE: &str = "es un enlace a otro sitio, no un archivo de esa carpeta";

/// Clona lo abierto, archivo o carpeta, en `destino`, que no puede existir.
///
/// # Errors
/// El del sistema: un disco que no sabe clonar da `ENOTSUP`, y otro disco, `EXDEV`.
pub(crate) fn clonar(abierto: &File, destino: &Path) -> std::io::Result<()> {
    let destino = CString::new(destino.as_os_str().as_bytes())?;
    // SAFETY: el descriptor y la cadena, terminada en cero, viven durante la llamada.
    let fin = unsafe {
        libc::fclonefileat(
            abierto.as_raw_fd(),
            libc::AT_FDCWD,
            destino.as_ptr(),
            CLONE_NOFOLLOW,
        )
    };
    if fin == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// De `sys/clonefile.h`: de un enlace se clona el enlace.
const CLONE_NOFOLLOW: u32 = 1;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;
    use std::os::unix::fs::symlink;

    #[test]
    fn no_se_pasa_por_ningun_enlace_ni_se_sale() {
        let b = std::env::temp_dir().join(format!("undaload-dentro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(b.join("obra/T1")).unwrap();
        std::fs::create_dir_all(b.join("fuera")).unwrap();
        let b = b.canonicalize().unwrap();
        let obra = b.join("obra");
        std::fs::write(obra.join("T1/a.mkv"), "mía").unwrap();
        std::fs::write(b.join("fuera/a.mkv"), "privado").unwrap();
        symlink(b.join("fuera/a.mkv"), obra.join("enlace.mkv")).unwrap();
        symlink(b.join("fuera"), obra.join("T2")).unwrap();
        symlink(&obra, b.join("otra")).unwrap();

        let mut leido = String::new();
        abrir(&obra, &obra.join("T1/a.mkv"))
            .unwrap()
            .read_to_string(&mut leido)
            .unwrap();
        assert_eq!(leido, "mía");
        for mala in ["enlace.mkv", "T2/a.mkv", "../fuera/a.mkv"] {
            assert!(abrir(&obra, &obra.join(mala)).is_err(), "{mala}");
        }
        assert!(abrir(&obra, &b.join("fuera/a.mkv")).is_err());
        assert!(raiz(&b.join("otra")).is_err() && raiz(&obra).unwrap() == obra);

        // Se clona lo que se abrió, aunque en su sitio haya ya otra cosa.
        let abierto = abrir(&obra, &obra.join("T1/a.mkv")).unwrap();
        std::fs::remove_file(obra.join("T1/a.mkv")).unwrap();
        symlink(b.join("fuera/a.mkv"), obra.join("T1/a.mkv")).unwrap();
        clonar(&abierto, &b.join("clon")).unwrap();
        assert_eq!(std::fs::read_to_string(b.join("clon")).unwrap(), "mía");
        let _ = std::fs::remove_dir_all(b);
    }
}
