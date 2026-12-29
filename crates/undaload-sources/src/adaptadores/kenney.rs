use crate::category::Category;
use crate::hit::SearchHit;
use crate::source::SourceKind;
use crate::texto::desescapar;

pub(crate) fn parse(cuerpo: &str, texto: &str) -> Result<Vec<SearchHit>, String> {
    let mut hits = Vec::new();
    let mut resto = cuerpo;
    const MARCA: &str = "href='https://kenney.nl/assets/";
    while let Some(pos) = resto.find(MARCA) {
        let tras = &resto[pos + MARCA.len()..];
        let fin = tras.find('\'').unwrap_or(tras.len());
        let ruta = &tras[..fin];
        let slug = ruta.rsplit('/').next().unwrap_or(ruta);
        let title = desescapar(&slug.replace(['-', '_'], " ")).into_owned();
        if !texto.is_empty()
            && !title.to_lowercase().contains(&texto.to_lowercase())
            && !ruta.to_lowercase().contains(&texto.to_lowercase())
        {
            resto = &tras[fin..];
            continue;
        }
        hits.push(SearchHit {
            title: title.clone(),
            source: SourceKind::Kenney,
            category: Category::Recursos,
            category_code: None,
            infohash: None,
            magnet: None,
            torrent_url: None,
            descarga_directa: None, // la página de origen, no un archivo
            idioma: crate::idioma::detectar(&title),
            trackers: vec![],
            size: None,
            seeders: None,
            leechers: None,
            file_count: None,
            grabs: None,
            added: None,
            imdb_id: None,
            sha256s: vec![],
            quality: None,
            source_url: Some(format!("https://kenney.nl/assets/{ruta}")),
            private: false,
            trusted: None,
            tambien_en: vec![],
            video: None,
            procedencia: Default::default(),
        });
        resto = &tras[fin..];
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respuesta_real_vacia_y_rota() {
        let hits = parse(
            include_str!("../../tests/fixtures/kenney-witch.html"),
            "witch",
        )
        .expect("real");
        assert!(hits.iter().all(|h| h.descarga_directa.is_none()));
        assert!(parse("", "witch").expect("vacía").is_empty());
        assert!(parse("<html></html>", "witch").expect("rota").is_empty());
    }
}
