//! Sitios de paso junto a los archivos de la persona: donde se prepara algo antes de ponerlo en su sitio.
//!
//! Llevan un trozo al azar y quien los usa los crea sin pisar: nunca se borra algo solo porque se llame como
//! el que hacía falta.

use std::path::{Path, PathBuf};

use crate::Result;

/// Un nombre oculto en `carpeta` que no usa nadie. No lo crea: quien lo use, con `create_new` o su
/// equivalente, y solo borra lo que haya creado.
///
/// # Errors
/// Si el sistema no da números al azar.
pub fn sitio(carpeta: &Path, que: &str, cola: &str) -> Result<PathBuf> {
    Ok(carpeta.join(format!(
        ".undaload-{que}-{}-{}{cola}",
        std::process::id(),
        crate::emision::token_aleatorio()?
    )))
}

/// Una carpeta oculta en `carpeta`, recién creada.
///
/// # Errors
/// Los de [`sitio`], y si no se puede crear.
pub(crate) fn carpeta(en: &Path, que: &str) -> Result<PathBuf> {
    let nueva = sitio(en, que, "")?;
    std::fs::create_dir(&nueva)?;
    Ok(nueva)
}

/// Prepara un archivo aparte con `hacer` y lo pone en `ruta` de una vez, en lugar de lo que hubiera. Si algo
/// falla, `ruta` sigue como estaba y no queda nada a medias.
///
/// # Errors
/// Lo que diga `hacer`, y si no se puede escribir en su carpeta.
pub fn escribir_entero(
    ruta: &Path,
    que: &str,
    hacer: impl FnOnce(std::fs::File) -> std::result::Result<(), String>,
) -> std::result::Result<(), String> {
    let causa = |e: std::io::Error| crate::fallos::causa(&e);
    let aparte = sitio(ruta.parent().ok_or("no tiene carpeta")?, que, "")
        .map_err(crate::fallos::en_frase)?;
    let archivo = std::fs::File::create_new(&aparte).map_err(causa)?;
    hacer(archivo)
        .and_then(|()| std::fs::rename(&aparte, ruta).map_err(causa))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&aparte);
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn lo_que_se_llama_parecido_no_se_toca() {
        let base = std::env::temp_dir().join(format!("undaload-de-paso-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        // Como se llamaba antes el sitio de paso del visor de imágenes.
        let suyo = base.join(format!(".{}-foto.png", std::process::id()));
        let ruta = base.join("foto.png");
        std::fs::write(&suyo, "de la persona").unwrap();
        std::fs::write(&ruta, "la de antes").unwrap();
        let hay = || std::fs::read_dir(&base).unwrap().count();
        let mal = escribir_entero(&ruta, "imagen", |_| Err("no sale".to_owned()));
        assert_eq!((mal, hay()), (Err("no sale".to_owned()), 2));
        assert_eq!(std::fs::read(&ruta).unwrap(), b"la de antes");
        escribir_entero(&ruta, "imagen", |mut a| {
            a.write_all(b"nueva").map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(std::fs::read(&ruta).unwrap(), b"nueva");
        assert_eq!(
            (std::fs::read(&suyo).unwrap(), hay()),
            (b"de la persona".to_vec(), 2)
        );
        assert_ne!(
            sitio(&base, "x", "").unwrap(),
            sitio(&base, "x", "").unwrap()
        );
        std::fs::remove_dir_all(&base).unwrap();
    }
}
