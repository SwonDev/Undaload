//! Escribir un texto en un archivo nuevo de la persona. Nunca encima de otro, ni a través de un enlace.

use std::fs::OpenOptions;
use std::io::{ErrorKind, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Component, Path, PathBuf};

use crate::Result;

/// Las vueltas que se dan buscando un nombre libre.
const HASTA: u32 = 999;

/// «Lista.md», «Lista 2.md»…
fn candidatos(nombre: &str) -> impl Iterator<Item = String> {
    let (base, punto) = match nombre.rsplit_once('.') {
        Some((base, tipo)) if !base.is_empty() => (base.to_owned(), format!(".{tipo}")),
        _ => (nombre.to_owned(), String::new()),
    };
    std::iter::once(nombre.to_owned()).chain((2..=HASTA).map(move |n| format!("{base} {n}{punto}")))
}

/// ¿Es un nombre y nada más? Con una barra o unos puntos iría a otro sitio, y con uno delante no se vería.
fn es_solo_un_nombre(nombre: &str) -> bool {
    let mut partes = Path::new(nombre).components();
    let uno = matches!(partes.next(), Some(Component::Normal(n)) if n == nombre);
    uno && partes.next().is_none()
        && !nombre.starts_with('.')
        && !nombre.contains([':', '\0', '\n'])
}

/// El nombre que quedaría en esa carpeta: el mismo, o con un número detrás si ya está cogido.
#[must_use]
pub fn nombre_libre(carpeta: &Path, nombre: &str) -> String {
    candidatos(nombre)
        .find(|n| carpeta.join(n).symlink_metadata().is_err())
        .unwrap_or_else(|| nombre.to_owned())
}

/// Lo escribe en un archivo nuevo de `carpeta` y dice cuál. `carpeta` tiene que ser la de verdad, sin enlaces por medio:
/// si ha cambiado desde que se le enseñó a la persona, no se escribe.
///
/// # Errors
/// Si el nombre lleva a otro sitio, la carpeta no es la que era o el disco no deja.
pub fn guardar_nuevo(carpeta: &Path, nombre: &str, texto: &str) -> Result<PathBuf> {
    if !es_solo_un_nombre(nombre) {
        return Err("ese nombre no vale para un archivo".into());
    }
    if carpeta.canonicalize()? != carpeta || !carpeta.is_dir() {
        return Err("esa carpeta ya no es la misma".into());
    }
    for n in candidatos(nombre) {
        let ruta = carpeta.join(n);
        // Todo o nada, y de una vez: si aparece otro con ese nombre entre mirar y escribir, tampoco se pisa.
        let abierto = OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&ruta);
        let mut archivo = match abierto {
            Ok(a) => a,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        };
        if let Err(e) = archivo
            .write_all(texto.as_bytes())
            .and_then(|()| archivo.sync_all())
        {
            // Es suyo y está a medias: no se deja.
            let _ = std::fs::remove_file(&ruta);
            return Err(e.into());
        }
        return Ok(ruta);
    }
    Err("ya hay demasiados con ese nombre".into())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn carpeta(que: &str) -> PathBuf {
        let base = std::env::temp_dir()
            .canonicalize()
            .expect("temporal")
            .join(format!("undaload-escrito-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("suya")).expect("carpeta");
        base
    }

    #[test]
    fn siempre_es_uno_nuevo_y_no_pisa_ninguno() {
        let base = carpeta("nuevo");
        let suya = base.join("suya");
        std::fs::write(suya.join("Lista.md"), "lo suyo").expect("ya estaba");
        // En el disco del Mac «lista.md» y «Lista.md» son el mismo.
        for (pide, queda) in [
            ("Lista.md", "Lista 2.md"),
            ("Lista.md", "Lista 3.md"),
            ("Otra.txt", "Otra.txt"),
        ] {
            assert_eq!(nombre_libre(&suya, pide), queda);
            let ruta = guardar_nuevo(&suya, pide, "uno\ndos\n").expect("se guarda");
            assert_eq!(ruta, suya.join(queda));
            assert_eq!(std::fs::read_to_string(ruta).expect("está"), "uno\ndos\n");
        }
        let antes = std::fs::read_to_string(suya.join("Lista.md")).expect("sigue");
        assert_eq!(antes, "lo suyo");
        std::fs::remove_dir_all(&base).expect("se borra");
    }

    #[test]
    fn un_nombre_que_lleva_a_otro_sitio_no_escribe_nada() {
        let base = carpeta("trampa");
        let suya = base.join("suya");
        for malo in [
            "",
            ".",
            "..",
            "../fuera.txt",
            "dentro/otro.txt",
            "/tmp/undaload-no.txt",
            ".oculto.txt",
            "a:b.txt",
            "dos\nlineas.txt",
            "suya/",
        ] {
            assert!(guardar_nuevo(&suya, malo, "x").is_err(), "{malo:?}");
        }
        assert_eq!(std::fs::read_dir(&suya).expect("carpeta").count(), 0);
        assert_eq!(std::fs::read_dir(&base).expect("base").count(), 1);
        std::fs::remove_dir_all(&base).expect("se borra");
    }

    #[test]
    fn no_se_escribe_a_traves_de_un_enlace() {
        use std::os::unix::fs::symlink;
        let base = carpeta("enlace");
        let (suya, fuera) = (base.join("suya"), base.join("fuera"));
        std::fs::create_dir(&fuera).expect("fuera");
        // Un enlace con el nombre pedido, también si no lleva a nada: se escribe al lado, y no donde diga él.
        symlink(fuera.join("robado.txt"), suya.join("Lista.txt")).expect("enlace");
        let ruta = guardar_nuevo(&suya, "Lista.txt", "x").expect("al lado");
        assert_eq!(ruta, suya.join("Lista 2.txt"));
        assert!(!fuera.join("robado.txt").exists());
        // La carpeta que se le enseñó ha pasado a ser un enlace a otra.
        std::fs::rename(&suya, base.join("antes")).expect("se aparta");
        symlink(&fuera, &suya).expect("enlace");
        assert!(guardar_nuevo(&suya, "Otra.txt", "x").is_err());
        assert_eq!(std::fs::read_dir(&fuera).expect("fuera").count(), 0);
        std::fs::remove_dir_all(&base).expect("se borra");
    }
}
