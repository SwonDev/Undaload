//! Resultado normalizado de una búsqueda y calidad de un torrent.

use crate::category::Category;
use crate::source::SourceKind;

/// Calidad extraída del título con `parse-torrent-title` (quality tokens removidos).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quality {
    /// Título sin quality tokens (forma canónica para dedupe).
    pub title: String,
    /// Año de estreno.
    pub year: Option<i64>,
    /// Temporada (series).
    pub season: Option<i64>,
    /// Episode (series).
    pub episode: Option<i64>,
    /// Resolución (`720p`, `1080p`, `2160p`).
    pub resolution: Option<String>,
    /// Grupo de release.
    pub group: Option<String>,
}

/// Parsea la calidad de un título de torrent (2.0.15, mismo autor que torrentio).
pub fn parse_quality(raw: &str) -> Quality {
    let parsed = parse_torrent_title::parse(raw);
    let title = parsed.title();
    Quality {
        title: if title.is_empty() {
            raw.to_owned()
        } else {
            title.to_owned()
        },
        year: parsed.year().and_then(|value| value.as_int()),
        season: parsed.season(),
        episode: parsed.episode(),
        resolution: parsed.resolution().map(str::to_owned),
        group: parsed.group().map(str::to_owned),
    }
}

/// Lo que se sabe de un vídeo o un audio publicado en una plataforma. La calidad va, como la de
/// los torrents, en [`Quality::resolution`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Video {
    /// Quién lo publica.
    pub autor: Option<String>,
    /// Cuánto dura.
    pub segundos: Option<u32>,
    /// Palabras clave declaradas por la publicación, que se revisan igual que el título y el canal.
    pub palabras_clave: Vec<String>,
}

/// Un torrent (o repo de modelos) normalizado, sin importar la fuente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    /// Título tal cual lo publica la fuente.
    pub title: String,
    /// Fuente que lo devolvió.
    pub source: SourceKind,
    /// Categoría (declarada por la fuente o inferida de su código).
    pub category: Category,
    /// Código de categoría bruto de la fuente (p. ej. `2040` en Torznab).
    pub category_code: Option<String>,
    /// Infohash v1 (SHA-1) cuando la fuente lo expone.
    pub infohash: Option<crate::hash::InfoHash>,
    /// Magnet completo (con `xt`, `dn`, `tr`, `ws`) cuando la fuente lo trae.
    pub magnet: Option<String>,
    /// URL `http`/`https` al archivo `.torrent` para fuentes sin magnet (o junto al magnet).
    pub torrent_url: Option<String>,
    /// URL `https://` de descarga directa para fuentes sin torrent (solo `https`).
    pub descarga_directa: Option<String>,
    /// Idioma detectado del título o declarado por la fuente.
    pub idioma: crate::idioma::Idioma,
    /// Trackers announce (propuestos de la fuente, sin fallback públicos).
    pub trackers: Vec<String>,
    /// Tamaño en bytes.
    pub size: Option<u64>,
    /// Seeders.
    pub seeders: Option<u64>,
    /// Leechers.
    pub leechers: Option<u64>,
    /// Número de archivos (manifests de modelos o Torznab `files`).
    pub file_count: Option<u64>,
    /// Descargas completadas / grabs (Torznab, Internet Archive).
    pub grabs: Option<u64>,
    /// Fecha de subida (unix seconds).
    pub added: Option<i64>,
    /// Identificador IMDb (`tt…`).
    pub imdb_id: Option<String>,
    /// SHA-256 de los archivos del manifest (para juntar el mismo modelo de varias fuentes).
    pub sha256s: Vec<String>,
    /// Calidad parseada del título.
    pub quality: Option<Quality>,
    /// URL de detalle en la fuente (su página, el repositorio…).
    pub source_url: Option<String>,
    /// BEP-27: privado, sin trackers de fallback.
    pub private: bool,
    /// La fuente dice que quien lo publica es de fiar.
    pub trusted: Option<bool>,
    /// Otras fuentes en las que apareció este mismo resultado tras deduplicar.
    pub tambien_en: Vec<SourceKind>,
    /// Solo en lo que viene de una plataforma de vídeo o audio.
    pub video: Option<Video>,
    /// De quién es y qué permite, donde la fuente lo dice.
    pub procedencia: crate::procedencia::Procedencia,
}

impl SearchHit {
    /// Magnet canónico: el de la fuente o uno construido con el infohash y los 11 trackers
    /// públicos de fallback (un torrent privado no recibe fallback).
    pub fn ensure_magnet(&mut self) {
        if self.magnet.is_some() || self.private {
            return;
        }
        let Some(hash) = self.infohash else { return };
        let name = self
            .quality
            .as_ref()
            .map_or(self.title.as_str(), |q| q.title.as_str());
        self.magnet = Some(crate::magnet::build_magnet(&hash, name, &self.trackers));
    }

    /// Comprueba si una URL es apta para `descarga_directa` (únicamente esquema `https://` válido).
    pub fn es_descarga_directa_valida(url: &str) -> bool {
        let limpia = url.trim();
        if limpia.is_empty() || limpia.bytes().any(|b| b <= b' ' || b == 0x7f) {
            return false;
        }
        reqwest::Url::parse(limpia).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some())
    }
}

/// Tokeniza en minúsculas separando por no-alfanuméricos (tokens vacíos descartados).
pub fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            current.push(ch.to_ascii_lowercase());
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_parsea_tokens_de_calidad() {
        let quality = parse_quality("Game.of.Thrones.S01E01.720p.HDTV.x264-CTU");
        assert_eq!(quality.title, "Game of Thrones");
        assert_eq!(quality.season, Some(1));
        assert_eq!(quality.episode, Some(1));
        assert_eq!(quality.resolution.as_deref(), Some("720p"));
        assert_eq!(quality.group.as_deref(), Some("CTU"));
    }

    #[test]
    fn quality_fallback_a_titulo_crudo() {
        let quality = parse_quality("Ubuntu 22.04 LTS");
        assert_eq!(quality.title, "Ubuntu 22.04 LTS");
        assert_eq!(quality.year, None);
    }

    #[test]
    fn tokenize_minusculas_y_separado() {
        assert_eq!(
            tokenize("The Witch (2021) [MULTi8]"),
            vec!["the", "witch", "2021", "multi8"]
        );
        assert_eq!(tokenize("a--b"), vec!["a", "b"]);
        assert!(tokenize("  ---  ").is_empty());
    }
}
