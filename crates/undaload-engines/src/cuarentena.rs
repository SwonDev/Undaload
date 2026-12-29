//! Cuarentena del gate (paso 1): directorio de staging fuera de la biblioteca + escritura de
//! la xattr `com.apple.quarantine` (flags «descarga de red» 0083, agente undaload) para que
//! Gatekeeper cubra lo descargado. Transmission/qBittorrent no necesariamente escriben la xattr
//! al descargar, así que la pone undaload.
//!
//! El valor sigue el formato de macOS `<flags hex>;<epoch hex>;<agente>`. Se pone en cada archivo que
//! acaba, así que se le pide al sistema sin abrir ningún programa.

use std::{
    ffi::{CStr, CString},
    fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::Result;

/// Flags de la xattr de cuarentena (0083: descarga de red, según el diseño del gate).
const FLAGS: &str = "0083";
/// Agente que marca la cuarentena.
const AGENTE: &str = "undaload";
/// Nombre de la xattr de cuarentena de macOS.
const XATTR: &CStr = c"com.apple.quarantine";
/// Máscara de bits de ejecución POSIX (`u+x`, `g+x`, `o+x`).
#[cfg(unix)]
const MASCARA_EJECUCION: u32 = 0o111;

/// Quita todos los permisos de ejecución de un archivo regular (no sigue enlaces simbólicos ni
/// toca carpetas).
pub fn quitar_ejecucion(ruta: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = fs::symlink_metadata(ruta)?;
        if !meta.file_type().is_file() {
            return Ok(());
        }
        let modo = meta.permissions().mode();
        let limpio = modo & !MASCARA_EJECUCION;
        if limpio != modo {
            fs::set_permissions(ruta, fs::Permissions::from_mode(limpio))?;
        }
    }
    #[cfg(not(unix))]
    let _ = ruta;
    Ok(())
}

/// Directorio de cuarentena del gate (staging fuera de la biblioteca).
pub struct Cuarentena {
    carpeta: PathBuf,
}

impl Cuarentena {
    /// Cuarentena en `carpeta` (se crea al aislar).
    pub fn nueva(carpeta: impl Into<PathBuf>) -> Self {
        Self {
            carpeta: carpeta.into(),
        }
    }

    /// Mueve `origen` a la cuarentena y escribe la xattr de cuarentena en el destino. Si ya hay un
    /// homónimo, el destino recibe un sufijo `-n`. Si `origen` ya está dentro de la cuarentena, se
    /// marca en sitio. Devuelve la ruta del archivo en cuarentena.
    pub fn aislar(&self, origen: &Path) -> Result<PathBuf> {
        fs::create_dir_all(&self.carpeta)?;
        let texto = origen
            .file_name()
            .map(|nombre| nombre.to_string_lossy().to_string())
            .unwrap_or_else(|| "cuarentena".to_string());
        let (stem, extension) = match texto.rsplit_once('.') {
            Some((stem, extension)) if !extension.is_empty() => {
                (stem.to_string(), Some(extension.to_string()))
            }
            _ => (texto.clone(), None),
        };
        let mut destino = self.carpeta.join(&texto);
        if destino != origen {
            let mut sufijo = 2;
            while destino.exists() {
                let nombre = match &extension {
                    Some(extension) => format!("{stem}-{sufijo}.{extension}"),
                    None => format!("{stem}-{sufijo}"),
                };
                destino = self.carpeta.join(nombre);
                sufijo += 1;
            }
            // Rename dentro del mismo volumen; si falla (p.ej. EXDEV entre volumes), copiar y
            // quitar el original.
            if fs::rename(origen, &destino).is_err() {
                fs::copy(origen, &destino)?;
                fs::remove_file(origen)?;
            }
        }
        self.marcar(&destino)?;
        Ok(destino)
    }

    /// Escribe la xattr `com.apple.quarantine` (flags 0083, agente undaload, epoch hex) en `ruta`
    /// y quita los permisos de ejecución si es un archivo regular.
    pub fn marcar(&self, ruta: &Path) -> Result<()> {
        let meta = fs::symlink_metadata(ruta)?;
        if meta.file_type().is_symlink() {
            return Err(format!(
                "no se marca en cuarentena un enlace simbólico: {}",
                ruta.display()
            )
            .into());
        }
        if meta.file_type().is_file() {
            quitar_ejecucion(ruta)?;
        }
        let epoch = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let valor = format!("{FLAGS};{epoch:x};{AGENTE}");
        let camino = CString::new(ruta.as_os_str().as_bytes())?;
        // SAFETY: los dos textos acaban en cero, y de `valor` se dice lo que mide.
        let puesta = unsafe {
            libc::setxattr(
                camino.as_ptr(),
                XATTR.as_ptr(),
                valor.as_ptr().cast(),
                valor.len(),
                0,
                libc::XATTR_NOFOLLOW,
            )
        };
        if puesta != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(())
    }

    /// Garantiza que un archivo regular tenga `com.apple.quarantine` y ningún permiso de
    /// ejecución, evitando reescribir la xattr si ya estaba presente.
    pub fn asegurar_si_falta(&self, ruta: &Path) -> Result<()> {
        let meta = fs::symlink_metadata(ruta)?;
        if !meta.file_type().is_file() {
            return Ok(());
        }
        quitar_ejecucion(ruta)?;
        if self.marca(ruta)?.is_some() {
            return Ok(());
        }
        self.marcar(ruta)
    }

    /// Valor de la xattr de cuarentena de `ruta` (`None` si no está marcada).
    pub fn marca(&self, ruta: &Path) -> Result<Option<String>> {
        let camino = CString::new(ruta.as_os_str().as_bytes())?;
        let mut valor = [0_u8; 256];
        // SAFETY: los dos textos acaban en cero, y de `valor` se dice lo que mide.
        let largo = unsafe {
            libc::getxattr(
                camino.as_ptr(),
                XATTR.as_ptr(),
                valor.as_mut_ptr().cast(),
                valor.len(),
                0,
                0,
            )
        };
        // Sin marca, sin archivo o en un disco que no las admite.
        let Ok(largo) = usize::try_from(largo) else {
            return Ok(None);
        };
        let puesta = String::from_utf8_lossy(&valor[..largo]);
        Ok(Some(puesta.trim().to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aislar_mueve_y_marca() {
        let base = std::env::temp_dir().join(format!(
            "undaload-engines-cuarentena-aislar-{}",
            std::process::id()
        ));
        let origen = base.join("origen");
        let cuarentena_dir = base.join("quarantine");
        fs::create_dir_all(&origen).expect("origen");
        let sintel = origen.join("sintel.mkv");
        fs::write(&sintel, b"\x1a\x45\xdf\xa3 datos").expect("write");
        let cuarentena = Cuarentena::nueva(&cuarentena_dir);
        let destino = cuarentena.aislar(&sintel).expect("aislar");
        assert_eq!(destino, cuarentena_dir.join("sintel.mkv"));
        assert!(destino.exists());
        assert!(!sintel.exists());
        let marca = cuarentena.marca(&destino).expect("marca").expect("alguna");
        assert!(marca.starts_with("0083;"));
        assert!(marca.ends_with(";undaload"));
        fs::remove_dir_all(&base).expect("teardown");
    }

    #[test]
    fn aislar_colision_sufijo() {
        let base = std::env::temp_dir().join(format!(
            "undaload-engines-cuarentena-colision-{}",
            std::process::id()
        ));
        let origen = base.join("origen");
        let cuarentena_dir = base.join("quarantine");
        fs::create_dir_all(&origen).expect("origen");
        fs::create_dir_all(&cuarentena_dir).expect("cuarentena");
        fs::write(cuarentena_dir.join("bait.exe"), b"ya ocupado").expect("ocupado");
        let primero = origen.join("bait.exe");
        fs::write(&primero, b"primero").expect("write");
        let cuarentena = Cuarentena::nueva(&cuarentena_dir);
        let destino = cuarentena.aislar(&primero).expect("aislar");
        assert_eq!(destino, cuarentena_dir.join("bait-2.exe"));
        fs::remove_dir_all(&base).expect("teardown");
    }

    #[test]
    fn aislar_ya_dentro_marca_en_sitio() {
        let base = std::env::temp_dir().join(format!(
            "undaload-engines-cuarentena-dentro-{}",
            std::process::id()
        ));
        let cuarentena_dir = base.join("quarantine");
        fs::create_dir_all(&cuarentena_dir).expect("cuarentena");
        let sintel = cuarentena_dir.join("sintel.mkv");
        fs::write(&sintel, b"\x1a\x45\xdf\xa3").expect("write");
        let cuarentena = Cuarentena::nueva(&cuarentena_dir);
        let destino = cuarentena.aislar(&sintel).expect("aislar");
        assert_eq!(destino, sintel);
        assert!(cuarentena.marca(&destino).expect("marca").is_some());
        fs::remove_dir_all(&base).expect("teardown");
    }

    #[test]
    fn marcar_y_marca_ida_y_vuelta() {
        let base = std::env::temp_dir().join(format!(
            "undaload-engines-cuarentena-marcar-{}",
            std::process::id()
        ));
        fs::create_dir_all(&base).expect("base");
        let ruta = base.join("nota.txt");
        fs::write(&ruta, b"hola").expect("write");
        let cuarentena = Cuarentena::nueva(base.join("quarantine"));
        // Sin marcar: None.
        assert_eq!(cuarentena.marca(&ruta).expect("marca"), None);
        cuarentena.marcar(&ruta).expect("marcar");
        let marca = cuarentena.marca(&ruta).expect("marca").expect("alguna");
        assert!(marca.starts_with("0083;"));
        assert!(marca.ends_with(";undaload"));
        fs::remove_dir_all(&base).expect("teardown");
    }

    #[cfg(unix)]
    #[test]
    fn marcar_y_aislar_quitan_permiso_de_ejecucion() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!(
            "undaload-engines-cuarentena-noexec-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("base");
        let ruta = base.join("script.sh");
        fs::write(&ruta, b"#!/bin/sh\necho hola\n").expect("write");
        fs::set_permissions(&ruta, fs::Permissions::from_mode(0o755)).expect("chmod");
        let cuarentena = Cuarentena::nueva(base.join("quarantine"));
        cuarentena.marcar(&ruta).expect("marcar");
        let modo = fs::metadata(&ruta).expect("meta").permissions().mode();
        assert_eq!(modo & 0o111, 0, "no debe quedar bit de ejecución");
        assert!(cuarentena.marca(&ruta).expect("marca").is_some());

        let otro = base.join("binario");
        fs::write(&otro, b"MZ").expect("write");
        fs::set_permissions(&otro, fs::Permissions::from_mode(0o711)).expect("chmod");
        let aislado = cuarentena.aislar(&otro).expect("aislar");
        let modo_aislado = fs::metadata(&aislado).expect("meta").permissions().mode();
        assert_eq!(modo_aislado & 0o111, 0);
        assert!(cuarentena.marca(&aislado).expect("marca").is_some());

        // Carpeta: nunca pierde el bit +x.
        let dir = base.join("sub");
        fs::create_dir_all(&dir).expect("sub");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).expect("chmod dir");
        quitar_ejecucion(&dir).expect("carpeta");
        assert_ne!(
            fs::metadata(&dir).expect("meta dir").permissions().mode() & 0o100,
            0
        );
        fs::remove_dir_all(&base).expect("teardown");
    }
}
