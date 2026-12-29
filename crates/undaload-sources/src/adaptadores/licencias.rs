//! Licencias que dejan copiar y compartir, reconocidas por su identificador o su dirección. Lo que
//! no esté aquí no se descarga: se abre su web.

/// El nombre corto de la licencia, o `None` si no es una de las abiertas conocidas.
pub(crate) fn abierta(licencia: &str) -> Option<String> {
    let l = licencia.trim().to_ascii_lowercase().replace('_', "-");
    if matches!(l.as_str(), "mit" | "mit license" | "mit licence")
        || matches!(
            l.trim_end_matches('/'),
            "https://opensource.org/licenses/mit"
                | "https://opensource.org/license/mit"
                | "https://spdx.org/licenses/mit.html"
        )
    {
        return Some("MIT".to_owned());
    }
    if l == "cc0"
        || l.ends_with("/licence/cc0")
        || l.contains("creativecommons.org/publicdomain/zero")
    {
        return Some("CC0".to_owned());
    }
    if l == "public-domain" || l.contains("creativecommons.org/publicdomain/mark") {
        return Some("dominio público".to_owned());
    }
    if l.contains("opendatacommons.org/licenses/") {
        return Some("Open Data Commons".to_owned());
    }
    // `cc-by-nc-sa`, `…/licence/CC_BY_4_0` o `creativecommons.org/licenses/by-sa/4.0/`.
    let clases = if let Some((_, resto)) = l.split_once("creativecommons.org/licenses/") {
        resto.split('/').next()?
    } else if let Some((_, resto)) = l.split_once("/licence/cc-") {
        resto.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-')
    } else {
        l.strip_prefix("cc-")?
    };
    ["by", "by-sa", "by-nc", "by-nc-sa", "by-nd", "by-nc-nd"]
        .contains(&clases)
        .then(|| format!("CC {}", clases.to_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::abierta;

    #[test]
    fn solo_se_reconoce_lo_que_de_verdad_es_abierto() {
        for (dicho, esperado) in [
            ("MIT", "MIT"),
            ("MIT License", "MIT"),
            ("cc-by", "CC BY"),
            ("cc-by-nc-nd", "CC BY-NC-ND"),
            ("cc0", "CC0"),
            ("public-domain", "dominio público"),
            (
                "http://publications.europa.eu/resource/authority/licence/CC_BY_4_0",
                "CC BY",
            ),
            (
                "https://creativecommons.org/licenses/by-sa/4.0/",
                "CC BY-SA",
            ),
            ("https://creativecommons.org/publicdomain/zero/1.0/", "CC0"),
        ] {
            assert_eq!(abierta(dicho).as_deref(), Some(esperado), "{dicho}");
        }
        for dicho in [
            "",
            "MIT-like",
            "other-oa",
            "publisher-specific-oa",
            "cc-bytes",
            "https://datos.madrid.es/bnode/Na9d3d6bf7af94280a3a09d415d3fab47",
            "https://ejemplo.org/aviso-legal",
        ] {
            assert_eq!(abierta(dicho), None, "{dicho}");
        }
    }
}
