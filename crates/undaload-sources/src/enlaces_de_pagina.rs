//! Enlaces que lleva una página.

use reqwest::Url;

use crate::texto::desescapar;

/// El servidor al que lleva una dirección, sin lo que pueda ir delante para disfrazarlo.
pub fn servidor(url: &str) -> Option<String> {
    Url::parse(url).ok()?.host_str().map(str::to_owned)
}

/// El enlace de una página que lleva a un archivo con el mismo nombre que `viejo`. De varios, el que
/// solo cambia en lo que va detrás de la ruta, como una firma; si tampoco lo hay, no se elige.
pub fn al_mismo_archivo(html: &str, pagina: &str, viejo: &str) -> Option<String> {
    let archivo = |url: &Url| {
        let nombre = url.path_segments()?.next_back()?.to_lowercase();
        nombre.contains('.').then_some(nombre)
    };
    let base = Url::parse(pagina).ok()?;
    let viejo = Url::parse(viejo).ok()?;
    let buscado = archivo(&viejo)?;
    let mut hallados: Vec<Url> = html
        .split("href=")
        .skip(1)
        .filter_map(|resto| {
            let comilla = resto.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let direccion = desescapar(resto[1..].split(comilla).next()?);
            let url = base.join(direccion.trim()).ok()?;
            (url.scheme() == "https" && archivo(&url)? == buscado).then_some(url)
        })
        .collect();
    hallados.sort();
    hallados.dedup();
    let misma_ruta = |u: &Url| u.host() == viejo.host() && u.path() == viejo.path();
    if hallados.len() > 1 {
        hallados.retain(misma_ruta);
    }
    let [unico] = hallados.try_into().ok()?;
    Some(unico.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGINA: &str = "https://ejemplo.org/libros/7";
    const VIEJO: &str = "https://cdn.ejemplo.org/a/Libro.epub?firma=1";

    #[test]
    fn solo_vale_el_unico_enlace_al_mismo_archivo() {
        let html = r#"<a href="/otro.pdf">PDF</a><a href='/b/libro.epub?firma=2&amp;x=1'>EPUB</a>
            <a href="/b/libro.epub?firma=2&amp;x=1">otra vez</a><a href=suelto.epub>"#;
        assert_eq!(
            al_mismo_archivo(html, PAGINA, VIEJO).as_deref(),
            Some("https://ejemplo.org/b/libro.epub?firma=2&x=1")
        );
        for malo in [
            r#"<a href="http://ejemplo.org/libro.epub">sin cifrar</a>"#,
            r#"<a href="/a/libro.epub">uno</a><a href="/b/libro.epub">dos</a>"#,
            r#"<a href="javascript:libro.epub">"#,
            "href=",
            "",
        ] {
            assert_eq!(al_mismo_archivo(malo, PAGINA, VIEJO), None, "{malo}");
        }
        // De dos con el mismo nombre, el que estaba en el mismo sitio.
        let dos = r#"<a href="https://cdn.ejemplo.org/a/Libro.epub?firma=2">EPUB</a>
            <a href="/enviar/libro.epub">a la nube</a>"#;
        assert_eq!(
            al_mismo_archivo(dos, PAGINA, VIEJO).as_deref(),
            Some("https://cdn.ejemplo.org/a/Libro.epub?firma=2")
        );
        // Sin un nombre de archivo no hay con qué reconocerlo.
        assert_eq!(
            al_mismo_archivo(html, PAGINA, "https://ejemplo.org/bajar"),
            None
        );
    }

    #[test]
    fn el_servidor_es_el_de_verdad() {
        assert_eq!(
            servidor("https://ubuntu.com@malo.example/x.iso").as_deref(),
            Some("malo.example")
        );
        assert_eq!(servidor("nada"), None);
    }
}
