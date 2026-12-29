//! A quién se le dice qué programa pregunta cuando se pregunta por Tor. El nombre es el mismo en todas las copias y no
//! lleva nada de la persona, pero dice que quien pregunta usa Undaload: solo va donde sin él no contestan. En lo demás no va
//! ninguno, y nunca el de un navegador.

use crate::source::SourceKind;

/// Lo exigen, según lo que publican o porque sin nombre no contestaron el 27 de diciembre de 2026. Cada uno vale también
/// para lo que cuelga de él.
const LO_EXIGEN: &[&str] = &[
    // Lo piden en sus condiciones.
    "wikimedia.org",
    "wikipedia.org",
    "wikidata.org",
    "wikisource.org",
    "musicbrainz.org",
    "coverartarchive.org",
    "openlibrary.org",
    "github.com",
    "githubusercontent.com",
    "crates.io",
    "modrinth.com",
    // Sin nombre no lo dieron, o no contestaron. Puede ser por otra cosa, pero no se deja de ver nada por probar.
    "assets.openstax.org",
    "cdn1.epicgames.com",
    "datos.gob.es",
    "gutenberg.org",
    "images.metmuseum.org",
    "izzysoft.de",
    "looploop.dev",
    "zenodo.org",
];

/// Las webs que ha puesto la persona: no se sabe cuáles son, y no se puede comprobar si contestan sin nombre.
const DE_LA_PERSONA: [SourceKind; 2] = [SourceKind::Propio, SourceKind::Torznab];

/// ¿Hay que decirle quién pregunta a ese servidor? `de`, la fuente por la que se le pregunta.
pub(crate) fn hay_que_decirlo(servidor: &str, de: &str) -> bool {
    if DE_LA_PERSONA.iter().any(|k| k.id() == de) {
        return true;
    }
    let servidor = servidor.trim_end_matches('.').to_ascii_lowercase();
    LO_EXIGEN.iter().any(|suyo| {
        servidor
            .strip_suffix(suyo)
            .is_some_and(|antes| antes.is_empty() || antes.ends_with('.'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_a_quien_lo_exige() {
        for si in ["commons.wikimedia.org", "API.GitHub.com", "crates.io."] {
            assert!(hay_que_decirlo(si, "fichas"), "{si}");
        }
        for no in [
            "fuente.example",
            "nogithub.com",
            "github.com.otra.example",
            "",
        ] {
            assert!(!hay_que_decirlo(no, "fichas"), "{no}");
        }
        assert!(hay_que_decirlo("la-suya.example", SourceKind::Propio.id()));
    }
}
