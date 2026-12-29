//! Qué se le puede dar a cada familia de tele sin tocarlo, y qué hay que convertir antes.

use std::path::Path;

use crate::para_tele::Flujo;
use crate::tecnica::Luz;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Familia {
    /// Las que lleva macOS.
    #[default]
    Apple,
    Google,
    /// Las del estándar de los fabricantes.
    Estandar,
}

/// Lo que admite una tele.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Admite {
    pub(crate) familia: Familia,
    /// Los tipos que dice admitir. Solo los del estándar lo cuentan.
    tipos: Vec<String>,
    /// Decodifica HEVC.
    hevc: bool,
    /// De HDR abre el corriente, pero no el de las cadenas de televisión.
    sin_hlg: bool,
    /// Entiende Dolby Vision.
    dolby: bool,
}

/// Con qué nombres llaman las teles a cada envase, primero el más corriente.
const ENVASES: &[(&[&str], &[&str])] = &[
    (&["mp4", "m4v"], &["video/mp4", "video/x-m4v"]),
    (
        &["mkv"],
        &[
            "video/x-matroska",
            "video/x-mkv",
            "video/mkv",
            "video/matroska",
        ],
    ),
    (
        &["mov"],
        &["video/quicktime", "video/mov", "video/x-quicktime"],
    ),
    (
        &["avi", "divx"],
        &[
            "video/avi",
            "video/x-msvideo",
            "video/x-divx",
            "video/divx",
            "video/msvideo",
        ],
    ),
    (
        &["ts", "m2ts"],
        &[
            "video/vnd.dlna.mpeg-tts",
            "video/mp2t",
            "video/mpeg",
            "video/x-mpegts",
        ],
    ),
    (&["mpg", "mpeg"], &["video/mpeg", "video/mpg"]),
    (&["webm"], &["video/webm"]),
    (&["mp3"], &["audio/mpeg", "audio/mp3", "audio/x-mp3"]),
    (&["flac"], &["audio/flac", "audio/x-flac"]),
    (&["m4a", "m4b"], &["audio/mp4", "audio/x-m4a", "audio/m4a"]),
    (
        &["ogg", "opus"],
        &["audio/ogg", "application/ogg", "audio/x-ogg"],
    ),
    (&["wav"], &["audio/wav", "audio/x-wav", "audio/wave"]),
];

/// Lo que admiten todas las del estándar, aunque no lo cuenten.
const DE_TODAS: [&str; 3] = ["video/mp4", "video/mpeg", "audio/mpeg"];

fn nombres(extension: &str) -> &'static [&'static str] {
    ENVASES
        .iter()
        .find(|(de, _)| de.contains(&extension))
        .map_or(&[], |(_, n)| n)
}

/// Los perfiles de 10 bits o con más color de H.264 no los decodifica ninguna tele.
fn h264_corriente(f: &Flujo) -> bool {
    f.codec == "h264"
        && !f
            .perfil
            .as_deref()
            .is_some_and(|p| p.contains("10") || p.contains("4:"))
}

fn hevc_corriente(f: &Flujo) -> bool {
    f.codec == "hevc" && !f.perfil.as_deref().is_some_and(|p| p.contains("4:"))
}

impl Admite {
    /// Lo del navegador de un móvil: MP4 y trozos de MP4, como las de Apple.
    pub(crate) fn de_un_movil() -> Self {
        Self {
            familia: Familia::Apple,
            hevc: true,
            ..Self::default()
        }
    }

    /// Lo de un aparato con lo de Google. Los Chromecast de antes de 2016, los de la tercera generación y
    /// las pantallas de cocina no pueden con HEVC.
    pub(crate) fn cast(modelo: &str) -> Self {
        let m = modelo.to_lowercase();
        // Lo dice Google: developers.google.com/cast/docs/media y support.google.com/chromecast/answer/3046409.
        let ultra = m.contains("ultra");
        Self {
            familia: Familia::Google,
            sin_hlg: ultra,
            dolby: ultra || (m.contains("google tv") && !m.contains("hd")),
            tipos: Vec::new(),
            hevc: !(m.is_empty()
                || m == "chromecast"
                || m.contains("hub")
                || m.contains("display")),
        }
    }

    /// Lo de uno del estándar, según la lista que da: «http-get:*:video/mp4:*,…».
    pub(crate) fn dlna(lista: &str, modelo: &str) -> Self {
        let mut tipos: Vec<String> = lista
            .split(',')
            .filter_map(|e| e.trim().split(':').nth(2))
            .map(|t| t.trim().to_ascii_lowercase())
            .filter(|t| t.contains('/') && t.len() < 80)
            .take(500)
            .collect();
        tipos.extend(DE_TODAS.map(str::to_owned));
        // Las de LG abren MKV desde siempre y no todas lo cuentan.
        if modelo.to_lowercase().contains("lg") {
            tipos.push("video/x-matroska".to_owned());
        }
        Self {
            familia: Familia::Estandar,
            tipos,
            hevc: true,
            ..Self::default()
        }
    }

    /// Con qué nombre se le da un archivo con esta extensión, si lo abre.
    fn envase(&self, extension: &str) -> Option<String> {
        let suyos = nombres(extension);
        match self.familia {
            Familia::Apple => {
                matches!(extension, "mp4" | "m4v" | "mov").then(|| suyos[0].to_owned())
            }
            Familia::Google => matches!(
                extension,
                "mp4" | "m4v" | "webm" | "mp3" | "flac" | "m4a" | "ogg" | "opus" | "wav"
            )
            .then(|| suyos[0].to_owned()),
            Familia::Estandar => suyos
                .iter()
                .find(|n| self.tipos.iter().any(|t| t == *n))
                .map(|n| (*n).to_owned()),
        }
    }

    /// Cómo se llaman los trozos seguidos que se le mandan mientras se convierte.
    pub(crate) fn seguido(&self) -> String {
        self.envase("ts").unwrap_or_else(|| "video/mpeg".to_owned())
    }

    /// Enseña esa luz como es. Un Dolby Vision puro, nadie: en cuanto se cambia de envase, deja de decir que lo es.
    fn luz(&self, f: &Flujo) -> bool {
        match f.luz {
            Some(Luz::DolbySola) => false,
            Some(Luz::Hlg) => !self.sin_hlg,
            _ => true,
        }
    }

    /// Decodifica esta imagen: al cambiar el envase se copia sin tocarla.
    pub(crate) fn imagen(&self, f: &Flujo) -> bool {
        h264_corriente(f)
            || (hevc_corriente(f) && self.luz(f) && (self.familia == Familia::Apple || self.hevc))
            || (self.familia == Familia::Estandar && f.codec == "mpeg2video")
    }

    /// Decodifica este sonido dentro de un vídeo convertido.
    pub(crate) fn sonido(&self, f: &Flujo) -> bool {
        let codec = f.codec.as_str();
        match self.familia {
            Familia::Apple => matches!(codec, "aac" | "ac3" | "eac3"),
            // Lo demás depende de lo que haya enchufado detrás de la tele.
            Familia::Google => codec == "aac",
            Familia::Estandar => matches!(codec, "aac" | "ac3" | "eac3" | "mp3" | "mp2"),
        }
    }

    /// Si el archivo se le puede dar sin tocarlo, con qué nombre.
    pub(crate) fn tal_cual(
        &self,
        nombre: &str,
        imagen: Option<&Flujo>,
        sonido: Option<&Flujo>,
    ) -> Option<String> {
        let extension = Path::new(nombre)
            .extension()?
            .to_str()?
            .to_ascii_lowercase();
        let mime = self.envase(&extension)?;
        let Some(imagen) = imagen else {
            // Lo que solo suena lleva dentro lo que dice su extensión, salvo estos dos.
            let vale = match (extension.as_str(), sonido.map(|s| s.codec.as_str())) {
                ("m4a" | "m4b", Some(c)) => c == "aac",
                ("ogg" | "opus", Some(c)) => matches!(c, "vorbis" | "opus"),
                _ => true,
            };
            return (vale && mime.starts_with("audio/")).then_some(mime);
        };
        let abierto = extension == "webm" && self.familia == Familia::Google;
        let brilla = imagen.luz.is_some_and(crate::sin_hdr::hace_falta);
        let se_ve = self.imagen(imagen)
            || (abierto
                && matches!(imagen.codec.as_str(), "vp8" | "vp9")
                && (!brilla || (self.hevc && self.luz(imagen))))
            // En su propio archivo, a quien entiende Dolby Vision se le da tal cual.
            || (self.dolby && imagen.codec == "hevc" && imagen.luz == Some(Luz::DolbySola));
        let suena = sonido.is_none_or(|s| {
            self.sonido(s)
                || (self.familia == Familia::Google && s.codec == "mp3")
                || (abierto && matches!(s.codec.as_str(), "opus" | "vorbis"))
        });
        (mime.starts_with("video/") && se_ve && suena).then_some(mime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flujo(codec: &str, perfil: Option<&str>) -> Flujo {
        Flujo {
            numero: 0,
            codec: codec.into(),
            perfil: perfil.map(str::to_owned),
            luz: None,
        }
    }

    #[test]
    fn cada_luz_solo_a_quien_la_ensena_bien() {
        let con = |luz| Flujo {
            luz: Some(luz),
            ..flujo("hevc", Some("Main 10"))
        };
        let da = |a: &Admite, luz| a.tal_cual("a.mp4", Some(&con(luz)), None).is_some();
        let (ultra, nuevo) = (
            Admite::cast("Chromecast Ultra"),
            Admite::cast("Google TV Streamer"),
        );
        for tele in [&ultra, &nuevo, &Admite::default(), &Admite::dlna("", "LG")] {
            assert!(
                da(tele, Luz::Hdr10) && tele.imagen(&con(Luz::Hdr10)),
                "{tele:?}"
            );
            assert!(
                !tele.imagen(&con(Luz::DolbySola)),
                "en otro envase, a nadie: {tele:?}"
            );
        }
        assert!(!da(&ultra, Luz::Hlg) && da(&nuevo, Luz::Hlg));
        assert!(da(&ultra, Luz::DolbySola) && da(&nuevo, Luz::DolbySola));
        for tele in [
            Admite::cast("Chromecast HD"),
            Admite::cast("BRAVIA 4K VH2"),
            Admite::default(),
        ] {
            assert!(
                !da(&tele, Luz::DolbySola),
                "saldría verde y morado: {tele:?}"
            );
        }
        let webm = Flujo {
            luz: Some(Luz::Hdr10),
            ..flujo("vp9", Some("Profile 2"))
        };
        assert!(nuevo.tal_cual("a.webm", Some(&webm), None).is_some());
        assert!(
            Admite::cast("Chromecast")
                .tal_cual("a.webm", Some(&webm), None)
                .is_none()
        );
    }

    const DE_LG: &str = "http-get:*:video/mp4:DLNA.ORG_PN=AVC_MP4_MP_SD_AAC_MULT5,http-get:*:video/x-matroska:*,http-get:*:video/mpeg:*,http-get:*:audio/mpeg:DLNA.ORG_PN=MP3";

    #[test]
    fn a_una_lg_se_le_da_un_mkv_tal_cual_y_a_un_chromecast_no() {
        let (h264, aac) = (flujo("h264", Some("High")), flujo("aac", None));
        let lg = Admite::dlna(DE_LG, "LG Electronics LG TV");
        let da = |a: &Admite, n: &str| a.tal_cual(n, Some(&h264), Some(&aac));
        assert_eq!(da(&lg, "a.mkv").as_deref(), Some("video/x-matroska"));
        assert_eq!(da(&lg, "a.AVI"), None, "no lo dice");
        let cast = Admite::cast("Chromecast");
        assert_eq!(da(&cast, "a.mkv"), None);
        assert_eq!(da(&cast, "a.mp4").as_deref(), Some("video/mp4"));
        // Lo que no se oiría no se da.
        assert_eq!(
            lg.tal_cual("a.mkv", Some(&h264), Some(&flujo("dts", None))),
            None
        );
        let ac3 = flujo("ac3", None);
        assert!(lg.tal_cual("a.mkv", Some(&h264), Some(&ac3)).is_some());
        assert_eq!(cast.tal_cual("a.mp4", Some(&h264), Some(&ac3)), None);
    }

    #[test]
    fn cada_una_llama_al_mismo_envase_a_su_manera() {
        let otra = Admite::dlna("http-get:*:video/x-mkv:*", "Samsung");
        let h264 = flujo("h264", None);
        assert_eq!(
            otra.tal_cual("a.mkv", Some(&h264), None).as_deref(),
            Some("video/x-mkv")
        );
        assert_eq!(otra.seguido(), "video/mpeg");
        let muda = Admite::dlna("", "");
        assert!(muda.tal_cual("a.mp4", Some(&h264), None).is_some());
        assert!(muda.tal_cual("a.mkv", Some(&h264), None).is_none());
    }

    #[test]
    fn hevc_solo_a_quien_puede_con_el() {
        let hevc = flujo("hevc", Some("Main 10"));
        assert!(!Admite::cast("Chromecast").imagen(&hevc));
        assert!(!Admite::cast("Google Nest Hub").imagen(&hevc));
        assert!(Admite::cast("Chromecast Ultra").imagen(&hevc));
        assert!(Admite::cast("BRAVIA 4K VH2").imagen(&hevc));
        assert!(Admite::default().imagen(&hevc));
        assert!(!Admite::default().imagen(&flujo("h264", Some("High 10"))));
    }

    #[test]
    fn la_musica_tambien() {
        let lg = Admite::dlna(DE_LG, "LG");
        let cast = Admite::cast("Google Home Mini");
        let flac = flujo("flac", None);
        assert_eq!(
            cast.tal_cual("a.flac", None, Some(&flac)).as_deref(),
            Some("audio/flac")
        );
        assert_eq!(lg.tal_cual("a.flac", None, Some(&flac)), None);
        assert!(
            lg.tal_cual("a.mp3", None, Some(&flujo("mp3", None)))
                .is_some()
        );
        assert_eq!(
            cast.tal_cual("a.m4a", None, Some(&flujo("alac", None))),
            None
        );
        assert_eq!(
            cast.tal_cual("a.wma", None, Some(&flujo("wmav2", None))),
            None
        );
    }
}
