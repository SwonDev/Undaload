//! Dónde ha ido a parar un archivo que ya no está en su sitio. Se le pregunta a Spotlight, que ya tiene la lista: recorrer
//! el disco tardaría minutos.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

/// Más es que Spotlight está rehaciendo su índice.
const PACIENCIA: Duration = Duration::from_secs(20);

/// Busca en este Mac el que estaba en `ruta`: se llama igual y, si se sabe lo que medía, mide lo mismo. Sin saberlo, solo
/// vale si no hay más que uno.
pub async fn buscar(ruta: PathBuf, tamano: Option<u64>) -> Option<PathBuf> {
    let nombre = ruta.file_name()?.to_str()?;
    let pregunta = tokio::process::Command::new("/usr/bin/mdfind")
        .args(["-0", &format!("kMDItemFSName == \"{}\"", literal(nombre))])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let dicho = tokio::time::timeout(PACIENCIA, pregunta).await.ok()?.ok()?;
    let hay: Vec<PathBuf> = dicho
        .stdout
        .split(|b| *b == 0)
        .filter(|r| !r.is_empty())
        .map(|r| OsStr::from_bytes(r).into())
        .collect();
    tokio::task::spawn_blocking(move || elegir(hay, &ruta, tamano))
        .await
        .ok()?
}

/// Un nombre dentro de una pregunta de Spotlight, sin que nada de él cuente como comodín ni la cierre.
fn literal(nombre: &str) -> String {
    let mut dicho = String::with_capacity(nombre.len());
    for c in nombre.chars() {
        if matches!(c, '"' | '\\' | '*') {
            dicho.push('\\');
        }
        dicho.push(c);
    }
    dicho
}

fn elegir(hay: Vec<PathBuf>, estaba: &Path, tamano: Option<u64>) -> Option<PathBuf> {
    let tirado = |r: &Path| {
        r.components()
            .any(|c| [".Trash", ".Trashes"].iter().any(|p| c.as_os_str() == *p))
    };
    let mide = |r: &Path| {
        let datos = r.metadata().ok().filter(std::fs::Metadata::is_file)?;
        tamano.is_none_or(|t| t == datos.len()).then_some(())
    };
    let mut valen = hay
        .into_iter()
        .filter(|r| r != estaba && !tirado(r) && mide(r).is_some());
    let primero = valen.next()?;
    (tamano.is_some() || valen.next().is_none()).then_some(primero)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_nombre_no_puede_salirse_de_la_pregunta() {
        assert_eq!(literal("Sintel (2010).mkv"), "Sintel (2010).mkv");
        assert_eq!(literal(r#"a" || b*\.mkv"#), r#"a\" || b\*\\.mkv"#);
    }

    #[test]
    fn se_elige_el_que_mide_lo_mismo_y_no_uno_tirado() {
        let base = std::env::temp_dir().join(format!("undaload-movido-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let pon = |carpeta: &str, cuerpo: &str| {
            let ruta = base.join(carpeta).join("Sintel.mkv");
            std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
            std::fs::write(&ruta, cuerpo).expect("archivo");
            ruta
        };
        let otra = pon("otra", "distinta");
        let suya = pon("Cine", "la misma");
        let corta = pon("corta", "x");
        let tirada = pon(".Trash", "la misma");
        let estaba = base.join("Descargas/Sintel.mkv");
        let hay = || vec![corta.clone(), tirada.clone(), suya.clone()];
        assert_eq!(elegir(hay(), &estaba, Some(8)), Some(suya.clone()));
        assert_eq!(elegir(hay(), &estaba, Some(9)), None);
        // Sin saber lo que medía, entre dos no se adivina.
        assert_eq!(elegir(hay(), &estaba, None), None);
        assert_eq!(
            elegir(vec![tirada, otra.clone()], &estaba, None),
            Some(otra)
        );
        assert_eq!(
            elegir(vec![base.join("no/Sintel.mkv")], &estaba, None),
            None
        );
        std::fs::remove_dir_all(&base).expect("limpiar");
    }
}
