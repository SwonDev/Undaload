//! El mismo contenido visto en varias fuentes es una sola fila, que suma sus rastreadores y recuerda
//! en cuáles está. «El mismo» es el mismo torrent (infohash), los mismos archivos (sus SHA-256) o, en
//! lo académico, el mismo DOI. El título no basta: dos calidades o dos idiomas de una obra se llaman
//! casi igual.

use crate::hash::InfoHash;
use crate::hit::SearchHit;
use crate::magnet::{add_trackers, merge_trackers, parse_magnet};

/// Algo que identifica el contenido sin lugar a dudas.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Identidad {
    /// El torrent.
    Torrent(InfoHash),
    /// Todas las huellas de sus archivos, ordenadas.
    Archivos(Vec<String>),
    /// El mismo trabajo académico.
    Doi(String),
    /// La misma ficha de un paquete artístico consultado directamente o a través de LoopLoop.
    Pagina(String),
}

/// Las identidades de un resultado; ninguna si nada lo distingue con certeza.
pub fn identidades(hit: &SearchHit) -> impl Iterator<Item = Identidad> {
    let torrent = hit.infohash.map(Identidad::Torrent);
    let archivos = (!hit.sha256s.is_empty()).then(|| {
        let mut huellas = hit.sha256s.clone();
        huellas.sort_unstable();
        Identidad::Archivos(huellas)
    });
    let doi = hit.procedencia.doi.clone().map(Identidad::Doi);
    let pagina = matches!(
        hit.source,
        crate::source::SourceKind::OpenGameArt | crate::source::SourceKind::LoopLoop
    )
    .then(|| hit.source_url.as_deref())
    .flatten()
    .and_then(|url| reqwest::Url::parse(url).ok())
    .filter(|url| url.scheme() == "https")
    .map(|mut url| {
        url.set_query(None);
        url.set_fragment(None);
        let path = url.path().trim_end_matches('/');
        Identidad::Pagina(format!(
            "{}://{}{}",
            url.scheme(),
            url.host_str().unwrap_or_default(),
            path
        ))
    });
    torrent.into_iter().chain(archivos).chain(doi).chain(pagina)
}

/// Suma a `destino` lo que `otro` sabe del mismo contenido. `destino` es el que se enseña y el que se
/// descarga: conviene que sea el que más gente comparte.
pub fn fundir(destino: &mut SearchHit, otro: &SearchHit) {
    for fuente in std::iter::once(otro.source).chain(otro.tambien_en.iter().copied()) {
        if fuente != destino.source && !destino.tambien_en.contains(&fuente) {
            destino.tambien_en.push(fuente);
        }
    }
    // Con los mismos archivos pero otro torrent es otro enjambre: ni su gente ni sus
    // rastreadores sirven para este.
    if destino.infohash.is_some() && otro.infohash.is_some() && destino.infohash != otro.infohash {
        return;
    }
    // Es el mismo enjambre visto dos veces: se toma la cuenta mayor, no la suma.
    // El mismo DOI en dos sitios: si solo uno da el archivo, se toma el suyo, con su licencia.
    let sin_archivo = |h: &SearchHit| {
        h.descarga_directa.is_none() && h.magnet.is_none() && h.torrent_url.is_none()
    };
    if destino.procedencia.doi.is_some()
        && destino.procedencia.doi == otro.procedencia.doi
        && sin_archivo(destino)
        && otro.descarga_directa.is_some()
    {
        destino.descarga_directa.clone_from(&otro.descarga_directa);
        destino.file_count = otro.file_count;
        destino
            .procedencia
            .licencia
            .clone_from(&otro.procedencia.licencia);
        destino
            .procedencia
            .licencia_url
            .clone_from(&otro.procedencia.licencia_url);
    }
    destino.procedencia.adulta |= otro.procedencia.adulta;
    destino.seeders = destino.seeders.max(otro.seeders);
    destino.leechers = destino.leechers.max(otro.leechers);
    destino.size = destino.size.or(otro.size);
    destino.added = destino.added.or(otro.added);
    destino.infohash = destino.infohash.or(otro.infohash);
    // El que va solo por I2P se queda como está: con un rastreador de fuera, o con el enlace de quien los trae, saldría la
    // dirección de verdad.
    if solo_i2p(destino) && !solo_i2p(otro) {
        return;
    }
    if destino.magnet.is_none() {
        destino.magnet.clone_from(&otro.magnet);
    }
    if destino.torrent_url.is_none() {
        destino.torrent_url.clone_from(&otro.torrent_url);
    }
    // A un torrent privado no se le añade ningún rastreador, venga de donde venga.
    if !destino.private && !otro.private {
        let del_enlace = otro
            .magnet
            .as_deref()
            .and_then(parse_magnet)
            .map(|m| m.trackers)
            .unwrap_or_default();
        destino.trackers = merge_trackers(
            &merge_trackers(&destino.trackers, &otro.trackers),
            &del_enlace,
        );
        if let Some(magnet) = &destino.magnet {
            destino.magnet = Some(add_trackers(magnet, &destino.trackers));
        }
    }
}

fn solo_i2p(hit: &SearchHit) -> bool {
    let del_enlace = hit.magnet.as_deref().and_then(parse_magnet);
    let del_enlace = del_enlace.map(|m| m.trackers).unwrap_or_default();
    crate::magnet::solo_i2p(hit.trackers.iter().chain(&del_enlace))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::category::Category;
    use crate::source::SourceKind;

    #[test]
    fn del_mismo_doi_se_conserva_el_pdf_venga_en_el_orden_que_venga() {
        let academico = |fuente, pdf: Option<&str>, licencia: Option<&str>| {
            let mut h =
                crate::adaptadores::comunes::resultado(fuente, Category::Otros, "Tesis".to_owned());
            h.procedencia.doi = Some("10.1/x".to_owned());
            h.descarga_directa = pdf.map(str::to_owned);
            h.procedencia.licencia = licencia.map(str::to_owned);
            h
        };
        let ficha = academico(SourceKind::OpenAire, None, None);
        let con_pdf = academico(
            SourceKind::OpenAlex,
            Some("https://ejemplo.org/a.pdf"),
            Some("cc-by"),
        );
        assert_eq!(identidades(&ficha).next(), identidades(&con_pdf).next());
        for (mut destino, otro) in [
            (ficha.clone(), con_pdf.clone()),
            (con_pdf.clone(), ficha.clone()),
        ] {
            fundir(&mut destino, &otro);
            assert_eq!(destino.descarga_directa, con_pdf.descarga_directa);
            assert_eq!(destino.procedencia.licencia.as_deref(), Some("cc-by"));
        }
    }

    #[test]
    fn una_ficha_de_open_game_art_y_looploop_es_un_mismo_paquete() {
        let paquete = |fuente, url: &str| {
            let mut hit = crate::adaptadores::comunes::resultado(
                fuente,
                crate::category::Category::Recursos,
                "Paquete de prueba".to_owned(),
            );
            hit.source_url = Some(url.to_owned());
            hit
        };
        let directo = paquete(
            SourceKind::OpenGameArt,
            "https://opengameart.org/content/paquete-demo/",
        );
        let indexado = paquete(
            SourceKind::LoopLoop,
            "https://opengameart.org/content/paquete-demo?ref=looploop#ficha",
        );
        let identidad = identidades(&directo)
            .find(|i| matches!(i, Identidad::Pagina(_)))
            .expect("ficha web");
        assert_eq!(
            identidades(&indexado).find(|i| matches!(i, Identidad::Pagina(_))),
            Some(identidad)
        );
    }
}
