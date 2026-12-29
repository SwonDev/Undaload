//! Lo común a las plataformas de vídeo y audio: cada resultado es una publicación, con su página,
//! que es de donde se baja o se ve. Nada de lo que dicen de sí mismas es de fiar.

use crate::category::Category;
use crate::hit::{SearchHit, Video};
use crate::source::SourceKind;
use crate::texto::desescapar;

use super::comunes::resultado;

/// Un resultado de plataforma, o `None` si no trae título o su página no es `https`.
pub fn publicacion(
    fuente: SourceKind,
    titulo: &str,
    pagina: String,
    autor: Option<&str>,
    segundos: Option<u32>,
) -> Option<SearchHit> {
    let titulo = limpio(titulo)?;
    if !pagina.starts_with("https://") {
        return None;
    }
    // YouTube y las demás no dicen de qué es cada vídeo.
    let categoria = Category::Otros;
    let mut hit = resultado(fuente, categoria, titulo);
    hit.source_url = Some(pagina);
    hit.video = Some(Video {
        autor: autor.and_then(limpio),
        segundos: segundos.filter(|s| *s > 0),
        palabras_clave: Vec::new(),
    });
    Some(hit)
}

/// Una línea, sin entidades ni caracteres de control.
fn limpio(texto: &str) -> Option<String> {
    let texto: String = desescapar(texto)
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(300)
        .collect();
    Some(texto.trim().to_owned()).filter(|t| !t.is_empty())
}
