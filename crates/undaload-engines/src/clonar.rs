//! Clona archivos y carpetas enteras sin que ocupen el doble, donde el disco sabe.

use std::ffi::CString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

/// Por qué no se ha podido.
#[derive(Debug, PartialEq, Eq)]
pub enum Fallo {
    /// Otra app tiene abiertos esos datos.
    Abierta,
    /// Otra cosa, dicha para la persona.
    Otro(String),
}

impl From<io::Error> for Fallo {
    fn from(e: io::Error) -> Self {
        Self::Otro(crate::fallos::causa(&e))
    }
}

fn en_c(ruta: &Path) -> io::Result<CString> {
    Ok(CString::new(ruta.as_os_str().as_bytes())?)
}

/// De `sys/clonefile.h`: un enlace se clona como enlace. `libc` no la trae.
const CLONE_NOFOLLOW: u32 = 1;

/// Clona un archivo o una carpeta entera. Donde el disco no sabe, lo copia.
pub(crate) fn clonar(de: &Path, a: &Path) -> Result<(), Fallo> {
    let (origen, destino) = (en_c(de)?, en_c(a)?);
    // SAFETY: las dos son cadenas de C vivas durante la llamada, que no guarda ninguna.
    if unsafe { libc::clonefile(origen.as_ptr(), destino.as_ptr(), CLONE_NOFOLLOW) } == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    if !matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EXDEV)) {
        return Err(e.into());
    }
    let hace_falta = ocupa(de, &|_, m| m.len())?;
    if crate::salud::espacio_libre_bytes(a.parent().unwrap_or(a)).is_some_and(|l| l < hace_falta) {
        return Err(io::Error::from_raw_os_error(libc::ENOSPC).into());
    }
    let como = libc::COPYFILE_METADATA
        | libc::COPYFILE_DATA
        | libc::COPYFILE_RECURSIVE
        | libc::COPYFILE_NOFOLLOW;
    // SAFETY: como arriba; sin estado, que admite nulo.
    if unsafe {
        libc::copyfile(
            origen.as_ptr(),
            destino.as_ptr(),
            std::ptr::null_mut(),
            como,
        )
    } == 0
    {
        Ok(())
    } else {
        Err(io::Error::last_os_error().into())
    }
}

fn ocupa(ruta: &Path, medir: &dyn Fn(&Path, &fs::Metadata) -> u64) -> io::Result<u64> {
    let m = ruta.symlink_metadata()?;
    if !m.is_dir() {
        return Ok(medir(ruta, &m));
    }
    fs::read_dir(ruta)?.try_fold(0, |van, e| Ok(van + ocupa(&e?.path(), medir)?))
}
