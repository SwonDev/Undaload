//! Con qué servidor se habló la primera vez, para que desde ahí sea el mismo. En una red de casa casi ninguno tiene un
//! certificado por el que responda nadie: lo que se puede saber es si ha cambiado.
//!
//! Una línea por servidor, «nas.local:21 huella»: es también como lo apunta `ssh`.

use std::path::Path;

/// Un certificado o una clave que no son los de siempre.
pub(super) const HA_CAMBIADO: &str = "Ese servidor no es el de siempre: puede que lo hayan cambiado, o que otro se haga pasar por él. Si es cosa tuya, quítalo de Fuentes y añádelo otra vez";

/// Cómo se le llama en la lista.
pub(super) fn nombre(servidor: &str, puerto: u16) -> String {
    format!("{}:{puerto}", servidor.to_ascii_lowercase())
}

fn de(linea: &str) -> Option<(&str, &str)> {
    linea.split_once(' ')
}

pub(super) fn huella(lista: &Path, nombre: &str) -> Option<String> {
    let todo = std::fs::read_to_string(lista).ok()?;
    let suya = todo.lines().filter_map(de).find(|(n, _)| *n == nombre)?;
    Some(suya.1.trim().to_owned())
}

/// Sin él no se sabría si cambia, y por eso no sigue si no se puede escribir.
pub(super) fn apuntar(lista: &Path, nombre: &str, huella: &str) -> crate::Result<()> {
    let mut todo = std::fs::read_to_string(lista).unwrap_or_default();
    todo.push_str(&format!("{nombre} {huella}\n"));
    crate::guardado::guardar(lista, todo.as_bytes())
}

pub(super) fn olvidar(lista: &Path, nombre: &str) -> crate::Result<()> {
    let Ok(todo) = std::fs::read_to_string(lista) else {
        return Ok(());
    };
    let quedan: String = todo
        .lines()
        .filter(|l| de(l).is_none_or(|(n, _)| n != nombre))
        .map(|l| format!("{l}\n"))
        .collect();
    if quedan.len() == todo.len() {
        return Ok(());
    }
    crate::guardado::guardar(lista, quedan.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_recuerda_uno_por_servidor_y_puerto_y_se_puede_olvidar() {
        let carpeta = std::env::temp_dir().join(format!("conocidos-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let lista = carpeta.join("lista");
        let (uno, otro) = (nombre("NAS.local", 21), nombre("nas.local", 2121));
        assert_eq!(huella(&lista, &uno), None);
        apuntar(&lista, &uno, "aa").expect("uno");
        apuntar(&lista, &otro, "ssh-ed25519 bb").expect("otro");
        olvidar(&lista, &uno).expect("fuera");
        assert_eq!(huella(&lista, &uno), None);
        assert_eq!(huella(&lista, &otro).as_deref(), Some("ssh-ed25519 bb"));
        let _ = std::fs::remove_dir_all(carpeta);
    }
}
