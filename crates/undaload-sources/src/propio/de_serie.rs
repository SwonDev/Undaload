//! Las webs en las que Undaload ya busca: no se añaden otra vez.

use reqwest::Url;

use crate::adaptadores::bases;
use crate::source::SourceKind;

/// Las que se consultan por una dirección que no se parece a la de su web.
const OTRAS: [(SourceKind, &str); 3] = [
    (SourceKind::EuropePmc, "europepmc.org"),
    (SourceKind::Nasa, "images.nasa.gov"),
    (SourceKind::Imslp, "imslp.org"),
];

/// Cuál es, si la dirección es la de su portada. La de algo de dentro —una carpeta, un canal— se añade: la persona quiere eso.
#[must_use]
pub fn de_serie(donde: &str) -> Option<SourceKind> {
    una_de(SourceKind::ALL, donde)
}

fn una_de(cuales: impl IntoIterator<Item = SourceKind>, donde: &str) -> Option<SourceKind> {
    let donde = donde.trim();
    let entera = if donde.contains("://") {
        donde.to_owned()
    } else {
        format!("https://{donde}")
    };
    let url = Url::parse(&entera).ok()?;
    if !url.path().trim_matches('/').is_empty() || url.query().is_some() || url.port().is_some() {
        return None;
    }
    let pelado = |h: &str| {
        let h = h.to_ascii_lowercase();
        let sin = ["www.", "api.", "rss."]
            .iter()
            .find_map(|p| h.strip_prefix(p));
        sin.map_or_else(|| h.clone(), str::to_owned)
    };
    let suyo = pelado(url.host_str()?);
    if let Some((cual, _)) = OTRAS.iter().find(|(_, h)| *h == suyo) {
        return Some(*cual);
    }
    // Tiene una por idioma, y se pregunta a la que toque.
    if suyo == "wikisource.org" || suyo.ends_with(".wikisource.org") {
        return Some(SourceKind::Wikisource);
    }
    cuales.into_iter().find(|k| {
        let mut suyas = bases(*k).into_iter().flatten();
        suyas.any(|b| {
            let host = Url::parse(b).ok().and_then(|u| u.host_str().map(pelado));
            host.as_deref() == Some(&*suyo)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_sabe_cual_viene_ya_y_lo_de_dentro_se_puede_anadir() {
        for (donde, cual) in [
            ("archive.org", Some(SourceKind::InternetArchive)),
            (
                "https://www.archive.org/",
                Some(SourceKind::InternetArchive),
            ),
            ("https://europepmc.org", Some(SourceKind::EuropePmc)),
            ("https://en.wikisource.org", Some(SourceKind::Wikisource)),
            ("https://archive.org/details/prelinger", None),
            ("https://noarchive.org", None),
            ("https://arxiv.org", None),
            ("", None),
        ] {
            assert_eq!(de_serie(donde), cual, "{donde}");
        }
    }
}
