//! A quién se le pregunta por cada cosa cuando no hace falta preguntar a todas: por un título suelto, por un tema, por los juegos de un
//! catálogo. Solo aquí se dice con su nombre.
//!
//! Una lista puede quedarse vacía: entonces no hay a quién preguntar, y quien la usa sigue sin ella.

use crate::category::Category;
use crate::source::SourceKind;

/// Por un título de esa clase. Pocas y que contesten pronto: se pregunta por una docena de títulos seguidos. A GitHub no, que sin
/// cuenta contesta sesenta preguntas por hora.
#[must_use]
pub fn por_un_titulo(clase: Category) -> &'static [SourceKind] {
    use SourceKind as F;
    match clase {
        Category::Games => &[],
        Category::Movies => &[F::InternetArchive],
        Category::Tv => &[],
        Category::Anime => &[],
        Category::Music => &[F::InternetArchive],
        Category::Libros => &[F::Gutenberg, F::LibriVox, F::InternetArchive],
        Category::Programas => programas(),
        _ => &[],
    }
}

/// El catálogo de programas. Ahí están también los juegos libres con versión para Mac.
#[must_use]
pub fn programas() -> &'static [SourceKind] {
    &[SourceKind::HomebrewCasks]
}

/// Por unas palabras: un género, una materia, quién lo firma.
#[must_use]
pub fn por_un_tema(clase: Category, para_oir: bool) -> &'static [SourceKind] {
    use SourceKind as F;
    match clase {
        Category::Libros if para_oir => &[F::LibriVox],
        // Wikisource no: sus libros se leen en su página, y aquí se propone lo que se puede tener.
        Category::Libros => &[F::Gutenberg, F::InternetArchive],
        Category::Music => &[F::InternetArchive],
        _ => &[F::InternetArchive],
    }
}

/// Aquí no hay ninguna.
#[must_use]
pub fn por_el_original() -> &'static [SourceKind] {
    &[]
}

/// Aquí no hay ninguna.
#[must_use]
pub fn por_los_dos_nombres(_: Category) -> &'static [SourceKind] {
    &[]
}

/// Aquí no hay ninguna.
#[must_use]
pub fn juegos_de_catalogo() -> Option<SourceKind> {
    None
}
