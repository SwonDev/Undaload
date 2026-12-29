//! Un `.strm` es un texto con la dirección de un vídeo: los usan Jellyfin, Emby y Kodi para tener en la carpeta lo que
//! está en otro sitio. Se saca la dirección y sigue el mismo camino que una pegada: se enseña, y la persona decide.
//!
//! Lo escribe cualquiera, así que solo vale una dirección web. Una ruta de este Mac, un `file:`, un `smb:` o un
//! complemento de Kodi no se abren.

use std::path::Path;

use reqwest::Url;

use crate::Result;

/// Una dirección cabe de sobra.
pub const MAXIMO: usize = 64 * 1024;

/// ¿Se llama como uno?
#[must_use]
pub fn lo_es(ruta: &Path) -> bool {
    ruta.extension().is_some_and(|e| {
        ["strm", "strmlnk"]
            .iter()
            .any(|s| e.eq_ignore_ascii_case(s))
    })
}

/// La dirección que lleva dentro.
///
/// # Errors
/// Si es demasiado grande para ser uno o no lleva una dirección web.
pub fn leer(datos: &[u8]) -> Result<String> {
    if datos.len() > MAXIMO {
        return Err(
            "ese archivo es demasiado grande para llevar solo la dirección de un vídeo".into(),
        );
    }
    let texto = String::from_utf8_lossy(datos);
    texto
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        // Con «#» van los comentarios y los ajustes de Kodi.
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        // Detrás de «|», Kodi admite cabeceras: no se mandan las que diga un archivo.
        .map(|l| l.split('|').next().unwrap_or(l))
        .and_then(|l| Url::parse(l).ok())
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
        .map(Into::into)
        .ok_or_else(|| "dentro no hay ninguna dirección web, y solo se pueden abrir esas".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_conoce_por_su_nombre() {
        assert!(lo_es(Path::new("/v/Película.STRM")) && lo_es(Path::new("a.strmlnk")));
        assert!(!lo_es(Path::new("/v/strm")) && !lo_es(Path::new("a.strm.txt")));
    }

    #[test]
    fn se_saca_la_direccion_y_nada_mas() {
        for (dentro, sale) in [
            ("https://v.example/a.mkv", "https://v.example/a.mkv"),
            (
                "\u{feff}\r\n#KODIPROP:x=1\r\n  http://v.example/m.m3u8?a=1|User-Agent=x&Cookie=y \r\nhttps://otra.example/\r\n",
                "http://v.example/m.m3u8?a=1",
            ),
        ] {
            assert_eq!(leer(dentro.as_bytes()).expect(dentro), sale);
        }
    }

    #[test]
    fn lo_que_no_es_una_direccion_web_no_se_abre() {
        for malo in [
            "",
            "# solo un comentario",
            "/Users/yo/privado.mkv",
            "../otra.mkv",
            "C:\\videos\\a.mkv",
            "\\\\servidor\\v\\a.mkv",
            "file:///etc/passwd",
            "smb://servidor/v/a.mkv",
            "rtsp://camara.example/",
            "plugin://plugin.video.x/?a=1",
            "javascript:alert(1)",
            "data:text/html,x",
            "https://",
            // Lo primero que dice es lo que manda.
            "file:///etc/passwd\nhttps://v.example/a.mkv",
        ] {
            assert!(leer(malo.as_bytes()).is_err(), "{malo}");
        }
        assert!(leer(&vec![b'a'; MAXIMO + 1]).is_err());
    }
}
