//! Lo nuevo de cada versión. Va dentro de la app y no en el manifiesto, que cualquiera que asalte el sitio
//! podría cambiar. De aquí salen también las notas de la publicación: solo se escriben una vez.

use serde::Deserialize;

const TODAS: &str = include_str!("novedades.json");
/// Las que se enseñan de una versión.
pub const POR_VERSION: usize = 3;

/// Algo nuevo que probar.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Novedad {
    /// Qué es, en pocas palabras.
    pub titulo: String,
    /// Para qué sirve.
    pub texto: String,
    /// Dibujo que la acompaña, por su nombre en la interfaz.
    pub dibujo: String,
    /// Adónde lleva «Probar», por su nombre en la interfaz.
    pub probar: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeUnaVersion {
    version: String,
    novedades: Vec<Novedad>,
}

/// Las de `version`; ninguna si no se han escrito.
#[must_use]
pub fn novedades_de(version: &str) -> Vec<Novedad> {
    leer(TODAS)
        .unwrap_or_default()
        .into_iter()
        .find(|v| v.version == version)
        .map(|v| v.novedades)
        .unwrap_or_default()
}

/// Las notas de la publicación de `version`, en Markdown. Nada si no están las tres.
#[must_use]
pub fn notas(version: &str) -> Option<String> {
    let novedades = novedades_de(version);
    (novedades.len() == POR_VERSION).then(|| {
        novedades
            .iter()
            .map(|n| format!("- **{}.** {}\n", n.titulo, n.texto))
            .collect()
    })
}

fn leer(texto: &str) -> serde_json::Result<Vec<DeUnaVersion>> {
    serde_json::from_str(texto)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn todas_estan_completas_y_en_orden() {
        let todas = leer(TODAS).expect("se entienden");
        let versiones: Vec<_> = todas.iter().map(|v| crate::secuencia(&v.version)).collect();
        assert!(versiones.iter().all(Option::is_some));
        assert!(
            versiones.windows(2).all(|v| v[0] > v[1]),
            "la última, primero"
        );
        for v in &todas {
            assert_eq!(v.novedades.len(), POR_VERSION, "{}", v.version);
            for n in &v.novedades {
                assert!(n.titulo.chars().count() <= 32, "{}", n.titulo);
                assert!(n.texto.chars().count() <= 130, "{}", n.texto);
                assert!(!format!("{}{}", n.titulo, n.texto).contains('—'));
            }
        }
        assert!(
            notas(env!("CARGO_PKG_VERSION")).is_some(),
            "faltan las de esta"
        );
        assert_eq!(notas("99.0.0"), None);
    }
}
