//! Un vídeo suelto: la dirección de su manifiesto (`.m3u8` o `.mpd`), que es lo que carga el reproductor de
//! muchas webs. La extensión del navegador puede añadirle de qué página sale y cómo se titula, en un
//! fragmento que no llega a ningún servidor.

use undaload_sources::magnet::{decodificar, encode_component};

use super::*;

/// Con qué empieza lo que añade la extensión.
const MARCA: &str = "undaload=";
const MAX_TITULO: usize = 300;

/// Lo que se sabe de un manifiesto por su dirección.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifiesto {
    /// Dónde está, sin lo añadido.
    pub url: String,
    /// El sitio en el que suena, sin decir en qué página: es lo que cuenta un navegador a otro servidor, y la
    /// dirección entera puede llevar datos de la sesión. Algunos solo lo dan si se viene de él.
    pub pagina: Option<String>,
    /// Cómo se titula esa página.
    pub titulo: Option<String>,
}

impl Manifiesto {
    /// El de esa dirección, si lo es.
    #[must_use]
    pub fn leer(direccion: &str) -> Option<Self> {
        let (url, fragmento) = direccion
            .trim()
            .split_once('#')
            .unwrap_or((direccion.trim(), ""));
        let ruta = reqwest::Url::parse(url).ok()?.path().to_ascii_lowercase();
        if ![".m3u8", ".mpd"].iter().any(|e| ruta.ends_with(e)) {
            return None;
        }
        let dicho: Value = fragmento
            .strip_prefix(MARCA)
            .map(decodificar)
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        Some(Self {
            url: url.to_owned(),
            pagina: direccion_web(&dicho["pagina"])
                .and_then(|p| reqwest::Url::parse(&p).ok())
                .map(|p| format!("{}/", p.origin().ascii_serialization())),
            titulo: texto(&dicho["titulo"]).map(|t| t.chars().take(MAX_TITULO).collect()),
        })
    }

    /// Es un `.m3u8`, y no un `.mpd`.
    pub(super) fn es_hls(&self) -> bool {
        let ruta = self.url.split(['?', '#']).next().unwrap_or(&self.url);
        ruta.to_ascii_lowercase().ends_with(".m3u8")
    }

    /// Su dirección con lo que se sabe de él, para guardarla y pedirla.
    #[must_use]
    pub fn direccion(&self) -> String {
        if self.pagina.is_none() && self.titulo.is_none() {
            return self.url.clone();
        }
        let dicho = json!({"pagina": self.pagina, "titulo": self.titulo}).to_string();
        let codificado = encode_component(&dicho);
        format!("{}#{MARCA}{codificado}", self.url)
    }
}

/// Le dice a `yt-dlp` de qué dirección se trata. El extractor general, que aceptaría cualquier página, solo se
/// enciende para un manifiesto.
pub(super) fn con_direccion(comando: &mut Command, direccion: &str) {
    con_procedencia(comando, direccion);
    match Manifiesto::leer(direccion) {
        Some(suelto) => comando.args(["--use-extractors", "generic", "--", &suelto.url]),
        None => comando.args(["--", direccion]),
    };
}

/// Desde qué página se pide un manifiesto.
pub(super) fn con_procedencia(comando: &mut Command, direccion: &str) {
    if let Some(pagina) = Manifiesto::leer(direccion).and_then(|m| m.pagina) {
        comando.args(["--add-headers", &format!("Referer:{pagina}")]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_reconoce_con_lo_que_anade_la_extension_y_sin_ello() {
        let solo = Manifiesto::leer("https://cdn.example/a/Master.M3U8?token=1").expect("lo es");
        assert_eq!(solo.url, "https://cdn.example/a/Master.M3U8?token=1");
        assert_eq!((solo.pagina, solo.titulo), (None, None));
        let con = Manifiesto::leer(
            "https://cdn.example/v.mpd#undaload=%7B%22pagina%22%3A%22https%3A%2F%2Fw.example%2Fver%3Fa%3D1%22%2C%22titulo%22%3A%22La%20canci%C3%B3n%22%7D",
        )
        .expect("lo es");
        assert_eq!(con.url, "https://cdn.example/v.mpd");
        assert_eq!(con.pagina.as_deref(), Some("https://w.example/"));
        assert_eq!(Manifiesto::leer(&con.direccion()), Some(con.clone()));
        assert_eq!(con.titulo.as_deref(), Some("La canción"));
        for no in [
            "https://w.example/ver?v=a.m3u8",
            "https://w.example/",
            "a.m3u8",
        ] {
            assert_eq!(Manifiesto::leer(no), None, "{no}");
        }
    }

    #[test]
    fn lo_que_escribe_una_web_no_se_cuela_en_las_cabeceras() {
        for pagina in ["file:///etc/passwd", "javascript:alert(1)", "nada"] {
            let direccion =
                format!("https://c.example/v.m3u8#undaload={{\"pagina\":\"{pagina}\"}}");
            assert_eq!(Manifiesto::leer(&direccion).expect("lo es").pagina, None);
        }
        let salto =
            "https://c.example/v.m3u8#undaload={\"pagina\":\"https://w.example/%0AX-Otra: 1\"}";
        let pagina = Manifiesto::leer(salto).and_then(|m| m.pagina);
        assert!(pagina.is_none_or(|p| !p.contains(['\n', '\r'])));
        // A medio codificar tampoco se rompe.
        assert!(Manifiesto::leer("https://c.example/v.m3u8#undaload=%7B%2").is_some());
    }
}
