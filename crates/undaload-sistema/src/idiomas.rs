//! Los idiomas que la persona tiene puestos en macOS, por orden.

use std::process::Command;
use std::sync::OnceLock;

/// Sus códigos («es-ES», «en-US»), el preferido primero. Si no se pueden leer, el español, que es el de la
/// app. Se preguntan una vez.
#[must_use]
pub fn preferidos() -> &'static [String] {
    static IDIOMAS: OnceLock<Vec<String>> = OnceLock::new();
    IDIOMAS.get_or_init(|| {
        let salida = Command::new("/usr/bin/defaults")
            .args(["read", "-g", "AppleLanguages"])
            .output();
        let leidos = salida
            .ok()
            .filter(|s| s.status.success())
            .map(|s| leer(&String::from_utf8_lossy(&s.stdout)))
            .unwrap_or_default();
        if leidos.is_empty() {
            vec!["es".to_owned()]
        } else {
            leidos
        }
    })
}

/// Una lista de las de `defaults`: un código por renglón, con comillas si lleva guion.
fn leer(texto: &str) -> Vec<String> {
    texto
        .lines()
        .map(|l| l.trim().trim_end_matches(',').trim_matches('"'))
        .filter(|l| {
            l.len() >= 2
                && l.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_la_lista_de_macos() {
        assert_eq!(
            leer("(\n    \"es-ES\",\n    \"en-US\",\n    ca\n)\n"),
            ["es-ES", "en-US", "ca"]
        );
        assert!(leer("(\n)\n").is_empty());
        assert!(!preferidos().is_empty());
    }
}
