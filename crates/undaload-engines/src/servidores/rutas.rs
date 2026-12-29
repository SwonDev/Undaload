//! Cómo se llamaría en un disco lo que tiene el servidor: «Series/Silo/Temporada 01/Silo - S01E03 - Máquinas.mkv».
//! El nombre sale de lo que el servidor sabe, y no del archivo que tenga: así un episodio es el mismo que el que
//! ya estaba en el Mac.

use std::path::{Component, Path, PathBuf};

use crate::directa::sanear_nombre;

/// La carpeta de la que cuelga todo. No existe: la raíz de macOS no se puede escribir, así que nadie puede hacerla.
const RAIZ: &str = "/.undaload-servidores";
/// Lo que puede medir cada parte del nombre, con sitio detrás para el número y la extensión.
const LARGO: usize = 120;

/// ¿Está en un servidor de casa, y no en un disco?
#[must_use]
pub fn es_de_servidor(ruta: &Path) -> bool {
    ruta.starts_with(RAIZ)
}

/// En cuál está.
#[must_use]
pub fn de_que_servidor(ruta: &Path) -> Option<&str> {
    match ruta.strip_prefix(RAIZ).ok()?.components().next()? {
        Component::Normal(id) => id.to_str(),
        _ => None,
    }
}

/// ¿Van seguidos? Los episodios de una serie, aunque sean de otra temporada, y los vídeos sueltos. Dos copias de una
/// película, no: detrás de una no va la otra.
pub(crate) fn van_juntos(a: &Path, b: &Path) -> bool {
    let partes = |r: &Path| {
        let suyo = r.strip_prefix(RAIZ).ok()?;
        let mut c = suyo.components().map(|c| c.as_os_str().to_owned());
        Some((c.next()?, c.next()?, c.next()?))
    };
    let (Some(x), Some(y)) = (partes(a), partes(b)) else {
        return false;
    };
    a == b || x == y && x.1 == "Series" || (&x.0, &x.1) == (&y.0, &y.1) && x.1 == "Vídeos"
}

/// Lo que hay que saber de algo para ponerle nombre.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Senas<'a> {
    pub titulo: &'a str,
    pub año: Option<u16>,
    /// De qué serie es, la temporada y los episodios que lleva: el primero y, si son varios, el último.
    pub serie: Option<(&'a str, u32, u32, Option<u32>)>,
    /// Es algo grabado en casa: ni película ni serie.
    pub suelto: bool,
    /// Cómo se llama esta copia, si el servidor tiene varias.
    pub copia: Option<&'a str>,
    pub extension: &'a str,
}

pub(super) fn ruta_de(servidor: &str, s: Senas<'_>) -> PathBuf {
    let copia = s
        .copia
        .map(|c| format!(" [{}]", limpio(c).replace(['[', ']'], "")))
        .unwrap_or_default();
    let raiz = Path::new(RAIZ).join(servidor);
    if let Some((serie, temporada, episodio, hasta)) = s.serie {
        let serie = limpio(serie);
        let hasta = hasta
            .filter(|h| *h > episodio)
            .map(|h| format!("-E{h:02}"))
            .unwrap_or_default();
        // «Episodio 3» no dice nada que no diga ya su número.
        let llano = s.titulo.to_lowercase();
        let suyo = (!llano.starts_with("episod") && llano.chars().any(char::is_alphabetic))
            .then(|| limpio(s.titulo));
        return raiz
            .join("Series")
            .join(&serie)
            .join(format!("Temporada {temporada:02}"))
            .join(format!(
                "{serie} - S{temporada:02}E{episodio:02}{hasta}{}{copia}.{}",
                suyo.map(|t| format!(" - {t}")).unwrap_or_default(),
                s.extension
            ));
    }
    let titulo = con_año(s.titulo, s.año);
    let archivo = format!("{titulo}{copia}.{}", s.extension);
    if s.suelto {
        return raiz.join("Vídeos").join(archivo);
    }
    raiz.join("Películas").join(&titulo).join(archivo)
}

/// El de unos subtítulos, junto a su vídeo.
pub(super) fn de_subtitulos(video: &Path, senas: &[&str], extension: &str) -> PathBuf {
    let tallo = video.file_stem().unwrap_or_default().to_string_lossy();
    let senas: String = senas
        .iter()
        .filter(|s| !s.trim().is_empty())
        .map(|s| limpio(s).replace('.', " "))
        .map(|s| format!(".{}", s.trim()))
        .collect();
    video.with_file_name(format!("{tallo}{senas}.{extension}"))
}

fn con_año(titulo: &str, año: Option<u16>) -> String {
    let titulo = limpio(titulo);
    match año {
        // Ya lo lleva puesto.
        Some(año) if !titulo.ends_with(&format!("({año})")) => format!("{titulo} ({año})"),
        _ => titulo,
    }
}

fn limpio(nombre: &str) -> String {
    // Una barra en un título es parte de él, y no una carpeta.
    let sin_barras: String = nombre
        .chars()
        .map(|c| if matches!(c, '/' | '\\') { '-' } else { c })
        .collect();
    let sano = sanear_nombre(&sin_barras);
    let corto: String = sano.chars().take(LARGO).collect();
    corto.trim_end_matches(['.', ' ']).to_owned()
}

/// La extensión de lo que dice el servidor que es: «mov,mp4,m4a,3gp» es un MP4.
pub(super) fn extension(contenedor: Option<&str>, ruta: Option<&str>) -> String {
    const CONOCIDAS: [&str; 16] = [
        "mkv", "mp4", "m4v", "webm", "avi", "mov", "ts", "m2ts", "mpg", "mpeg", "wmv", "flv",
        "ogv", "3gp", "vob", "mts",
    ];
    // El archivo lo dice mejor: «m2ts» y «ts» son lo mismo para el servidor.
    let suya = ruta
        .and_then(|r| r.rsplit_once('.'))
        .map(|(_, e)| e.to_ascii_lowercase())
        .filter(|e| CONOCIDAS.contains(&e.as_str()));
    let dicho = contenedor.unwrap_or_default().to_ascii_lowercase();
    let partes = || dicho.split(',').map(str::trim);
    suya.or_else(|| {
        if partes().any(|p| p == "mp4") {
            return Some("mp4".to_owned());
        }
        let hallada = partes().find_map(|p| match p {
            "matroska" => Some("mkv"),
            "mpegts" => Some("ts"),
            "asf" => Some("wmv"),
            otra => CONOCIDAS.iter().copied().find(|c| *c == otra),
        });
        hallada.map(str::to_owned)
    })
    .unwrap_or_else(|| "mkv".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_cosa_tiene_el_nombre_que_tendria_en_un_disco() {
        let episodio = Senas {
            titulo: "Máquinas",
            serie: Some(("Silo", 1, 3, None)),
            extension: "mkv",
            ..Senas::default()
        };
        let ruta = ruta_de("abc", episodio);
        assert_eq!(
            ruta,
            Path::new(
                "/.undaload-servidores/abc/Series/Silo/Temporada 01/Silo - S01E03 - Máquinas.mkv"
            )
        );
        assert!(es_de_servidor(&ruta));
        assert_eq!(de_que_servidor(&ruta), Some("abc"));
        assert!(!es_de_servidor(Path::new("/Volumes/Cine/a.mkv")));
        assert_eq!(
            de_subtitulos(&ruta, &["spa", "forced"], "srt")
                .file_name()
                .unwrap(),
            "Silo - S01E03 - Máquinas.spa.forced.srt"
        );
        let doble = Senas {
            titulo: "Episodio 1",
            serie: Some(("Silo", 2, 1, Some(2))),
            ..episodio
        };
        assert!(ruta_de("abc", doble).ends_with("Silo - S02E01-E02.mkv"));
        let copia = Senas {
            titulo: "Metrópolis (1927)",
            año: Some(1927),
            copia: Some("4K [HDR]"),
            extension: "mp4",
            ..Senas::default()
        };
        assert!(
            ruta_de("abc", copia)
                .ends_with("Películas/Metrópolis (1927)/Metrópolis (1927) [4K HDR].mp4")
        );
    }

    #[test]
    fn detras_de_un_episodio_van_los_de_su_serie_y_de_una_pelicula_nada() {
        let r = |s: &str| Path::new(RAIZ).join(s);
        for (a, b, juntos) in [
            (
                "a/Series/Silo/Temporada 01/x.mkv",
                "a/Series/Silo/Temporada 02/y.mkv",
                true,
            ),
            (
                "a/Series/Silo/Temporada 01/x.mkv",
                "a/Series/Otra/Temporada 01/y.mkv",
                false,
            ),
            (
                "a/Series/Silo/Temporada 01/x.mkv",
                "b/Series/Silo/Temporada 01/x.mkv",
                false,
            ),
            (
                "a/Películas/M (1927)/M (1927) [4K].mkv",
                "a/Películas/M (1927)/M (1927) [HD].mkv",
                false,
            ),
            ("a/Vídeos/uno.mkv", "a/Vídeos/dos.mkv", true),
        ] {
            assert_eq!(van_juntos(&r(a), &r(b)), juntos, "{a} y {b}");
        }
    }

    /// El servidor no es de fiar: lo que diga no puede sacar una ruta de su carpeta ni disfrazarla.
    #[test]
    fn un_titulo_malo_no_sale_de_su_carpeta() {
        for titulo in [
            "../../etc/passwd",
            "..",
            "/",
            "",
            "a\u{202e}vkm.exe",
            "\0",
            &"ñ".repeat(4_000),
        ] {
            for serie in [None, Some((titulo, 1, 1, None))] {
                let ruta = ruta_de(
                    "abc",
                    Senas {
                        titulo,
                        serie,
                        extension: "mkv",
                        ..Senas::default()
                    },
                );
                assert_eq!(de_que_servidor(&ruta), Some("abc"), "{titulo}");
                assert!(
                    ruta.components()
                        .all(|c| !matches!(c, Component::ParentDir)),
                    "{ruta:?}"
                );
                let nombre = ruta.file_name().unwrap().to_str().unwrap();
                assert!(
                    nombre.chars().count() < 300 && !nombre.contains('\u{202e}'),
                    "{nombre}"
                );
            }
        }
    }

    #[test]
    fn la_extension_sale_de_lo_que_dice_el_servidor() {
        for (contenedor, ruta, sale) in [
            (Some("mov,mp4,m4a,3gp,3g2,mj2"), None, "mp4"),
            (Some("matroska,webm"), None, "mkv"),
            (Some("ts"), Some("/media/a.M2TS"), "m2ts"),
            (Some("raro"), Some("/media/a.exe"), "mkv"),
            (None, None, "mkv"),
        ] {
            assert_eq!(extension(contenedor, ruta), sale, "{contenedor:?} {ruta:?}");
        }
    }
}
