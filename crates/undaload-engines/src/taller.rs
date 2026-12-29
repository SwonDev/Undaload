//! El taller, donde se abre lo que viene de fuera para enseñarlo. Es [`undaload_taller`], con su puerta: los
//! archivos se le dan ya abiertos y comprobados.

use std::path::Path;

pub use undaload_taller::*;

use crate::Result;

/// Lo que enseña macOS del archivo de `ruta`, que no puede ser un enlace: como [`undaload_taller::vista_previa`].
///
/// # Errors
/// Si no se puede leer, o macOS no sabe enseñarlo.
pub fn segun_macos(lanzador: &Lanzador, ruta: &Path) -> Result<std::fs::File> {
    let archivo = crate::dentro::abrir_suelto(ruta)?;
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    vista_previa(lanzador, &archivo, &nombre).map_err(|e| e.to_string().into())
}

/// Le da al taller el archivo de `ruta`, que no puede ser un enlace.
///
/// # Errors
/// Si no está, no se puede leer o es un enlace.
pub fn abrir(taller: &Taller, ruta: &Path) -> Result<Documento> {
    let archivo = crate::dentro::abrir_suelto(ruta)?;
    if !archivo.metadata()?.is_file() {
        return Err("no es un archivo".into());
    }
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    Ok(taller.abrir_con(archivo, &nombre, vecinos(ruta)))
}

/// Lo que está al lado de `ruta` y le hace falta: los puntos de un glTF, los colores de un OBJ o los sonidos de una
/// música de consola. Primero, el que más se le parezca en el nombre.
fn vecinos(ruta: &Path) -> Vec<(std::fs::File, String)> {
    /// De qué, qué busca y cuántos: hay músicas con más de un archivo de sonidos.
    const PAREJAS: [(&str, &str, usize); 12] = [
        ("gltf", "bin", 1),
        ("obj", "mtl", 1),
        ("minipsf", "psflib", VECINOS),
        ("psf", "psflib", VECINOS),
        ("minissf", "ssflib", VECINOS),
        ("ssf", "ssflib", VECINOS),
        ("minigsf", "gsflib", VECINOS),
        ("gsf", "gsflib", VECINOS),
        ("mini2sf", "2sflib", VECINOS),
        ("2sf", "2sflib", VECINOS),
        ("minincsf", "ncsflib", VECINOS),
        ("ncsf", "ncsflib", VECINOS),
    ];
    /// Una carpeta con más cosas no es la de una pieza.
    const MAX_AL_LADO: usize = 2_000;
    let texto = |t: Option<&std::ffi::OsStr>| t.and_then(|t| t.to_str()).map(str::to_owned);
    let (Some(suya), Some(nombre), Some(carpeta)) = (
        texto(ruta.extension()),
        texto(ruta.file_name()),
        ruta.parent(),
    ) else {
        return Vec::new();
    };
    let Some((_, busca, cuantos)) = PAREJAS.iter().find(|p| suya.eq_ignore_ascii_case(p.0)) else {
        return Vec::new();
    };
    let iguales = |otro: &str| {
        nombre
            .chars()
            .zip(otro.chars())
            .take_while(|(a, b)| a == b)
            .count()
    };
    let mut hay: Vec<String> = std::fs::read_dir(carpeta)
        .into_iter()
        .flatten()
        .take(MAX_AL_LADO)
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            Path::new(n)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(busca))
        })
        .collect();
    hay.sort_by(|a, b| iguales(b).cmp(&iguales(a)).then_with(|| a.cmp(b)));
    let abrir = |otro: String| {
        let archivo = crate::dentro::abrir_suelto(&ruta.with_file_name(&otro)).ok()?;
        let normal = archivo.metadata().is_ok_and(|m| m.is_file());
        normal.then_some((archivo, otro))
    };
    hay.into_iter().take(*cuantos).filter_map(abrir).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_va_con_ella_lo_que_puede_hacerle_falta() {
        let carpeta = std::env::temp_dir().join(format!("undaload-vecinos-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        for n in [
            "Faro 2.gsflib",
            "aparte.GSFLIB",
            "faro.psflib",
            "faro.txt",
            "Faro 01.minigsf",
        ] {
            std::fs::write(carpeta.join(n), n).expect(n);
        }
        std::os::unix::fs::symlink("/etc/hosts", carpeta.join("enlace.gsflib")).expect("enlace");
        let de = |nombre: &str| -> Vec<String> {
            let suyos = vecinos(&carpeta.join(nombre));
            suyos.into_iter().map(|v| v.1).collect()
        };
        assert_eq!(de("Faro 01.minigsf"), ["Faro 2.gsflib", "aparte.GSFLIB"]);
        assert_eq!(de("Faro 01.minipsf"), ["faro.psflib"]);
        assert!(de("faro.txt").is_empty());
        std::fs::remove_dir_all(&carpeta).expect("se borra");
    }
}
