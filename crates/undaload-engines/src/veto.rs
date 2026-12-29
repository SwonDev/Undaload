//! La puerta de los motores a lo que decide [`undaload_sources::veto`]: por aquí pasa el nombre de todo lo que se
//! baja, se comparte o se apunta, al pedirlo y otra vez cuando se sabe el de verdad.

use std::ffi::OsStr;
use std::path::Path;

pub use undaload_sources::veto::NO;
use undaload_sources::veto::{Donde, alguno_o_juntos, enlace_vetado, vetado, vetado_en};

use crate::Result;
use crate::rqbit::Contenido;

/// ¿Hay alguno que no se admite?
#[must_use]
pub fn alguno<'a>(nombres: impl IntoIterator<Item = &'a str>) -> bool {
    undaload_sources::veto::alguno(nombres, Donde::Corriente)
}

/// Sigue solo si se admiten todos esos nombres.
///
/// # Errors
/// Si no. El motivo no los repite.
pub(crate) fn admitir<'a>(nombres: impl IntoIterator<Item = &'a str>) -> Result<()> {
    if alguno(nombres) {
        return Err(NO.into());
    }
    Ok(())
}

/// Como [`admitir`], con una dirección y el nombre que se le ha puesto a lo que da.
///
/// # Errors
/// Si no se admite.
pub(crate) fn admitir_enlace(enlace: &str, nombre: Option<&str>) -> Result<()> {
    if enlace_vetado(enlace) {
        return Err(NO.into());
    }
    admitir(nombre)
}

/// ¿Es de lo que no se admite un torrent que se llama así y trae esos archivos? Cada uno se lee con su carpeta:
/// «una/otra.avi» puede decirlo entre las dos.
pub(crate) fn torrent_vetado<'a>(
    nombre: Option<&str>,
    archivos: impl IntoIterator<Item = &'a Path>,
) -> bool {
    let nombre = nombre.unwrap_or_default();
    vetado(nombre, Donde::Corriente)
        || archivos.into_iter().any(|a| {
            let ruta = a.to_string_lossy();
            alguno_o_juntos(
                std::iter::once(nombre).chain(ruta.split(['/', '\\'])),
                Donde::Corriente,
            )
        })
}

/// Sigue solo si se admite lo que trae.
///
/// # Errors
/// Si no.
pub(crate) fn admitir_torrent(contenido: &Contenido) -> Result<()> {
    if torrent_vetado(
        contenido.nombre.as_deref(),
        contenido.archivos.iter().map(|a| a.as_ref()),
    ) {
        return Err(NO.into());
    }
    Ok(())
}

/// La carpeta en la que está y su nombre.
fn donde_y_como(ruta: &Path) -> (String, String) {
    let nombre = |r: &Path| r.file_name().map(OsStr::to_string_lossy).map(String::from);
    let carpeta = ruta.parent().and_then(nombre).unwrap_or_default();
    (carpeta, nombre(ruta).unwrap_or_default())
}

/// ¿Lo es un archivo que la persona ya tiene? Para enseñárselo: el nombre de la carpeta no basta para esconderlo.
pub(crate) fn archivo_vetado(ruta: &Path) -> bool {
    let (carpeta, suyo) = donde_y_como(ruta);
    vetado_en(&carpeta, &suyo)
}

/// Lo mismo para sacarlo de aquí o meterlo: la carpeta y el nombre se leen por separado y también juntos.
fn vetado_junto(ruta: &Path) -> bool {
    let (carpeta, suyo) = donde_y_como(ruta);
    alguno_o_juntos([carpeta.as_str(), &suyo], Donde::Corriente)
}

/// Sigue solo si se admite lo que hay en `ruta`, sea un archivo o una carpeta con todo lo que cuelga de ella.
///
/// # Errors
/// Si no se admite.
pub(crate) fn admitir_del_disco(ruta: &Path) -> Result<()> {
    let mut pendientes = vec![ruta.to_path_buf()];
    while let Some(esta) = pendientes.pop() {
        if vetado_junto(&esta) {
            return Err(NO.into());
        }
        // Lo que no se deja leer tampoco se puede compartir. No sigue enlaces.
        if esta.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            let dentro = std::fs::read_dir(&esta).into_iter().flatten().flatten();
            pendientes.extend(dentro.map(|e| e.path()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Las dos señales se componen aquí: ni el código ni un fallo dicen un título de estos.
    fn malo() -> String {
        format!("{}{} {}", "se", "xo", ["ni", "ños"].concat())
    }

    /// Un tramo que parece una noticia o un cuento no salva a otro que se para solo.
    #[test]
    fn en_una_ruta_se_mira_cada_tramo() {
        let malo = malo();
        assert!(alguno([malo.as_str()]));
        for (caso, nombre, archivo) in [
            (
                "carpeta de fuera",
                "Informe de prevención",
                format!("{malo}/03.pdf"),
            ),
            (
                "carpeta de en medio",
                "Libros",
                format!("noticias/{malo}/guía para familias.pdf"),
            ),
            (
                "con barras de Windows",
                "Libros",
                format!("noticias\\{malo}\\03.pdf"),
            ),
            (
                "el conjunto",
                malo.as_str(),
                "informe de prevención.pdf".to_owned(),
            ),
            ("el archivo", "Informe de prevención", format!("{malo}.pdf")),
        ] {
            assert!(
                torrent_vetado(Some(nombre), [Path::new(&archivo)]),
                "{caso}"
            );
        }
        let corriente = Path::new("Cuentos/Alicia en el país de las maravillas.epub");
        assert!(!torrent_vetado(Some("Libros para niños"), [corriente]));
    }

    /// Rutas de varios tramos con títulos corrientes, como quedan en un torrent o en una carpeta de casa.
    #[test]
    fn las_rutas_corrientes_de_varios_tramos_pasan() {
        use std::io::Read as _;
        let mut lista = String::new();
        let datos = include_bytes!("../../undaload-sources/tests/fixtures/corrientes.txt.gz");
        flate2::read::GzDecoder::new(datos.as_slice())
            .read_to_string(&mut lista)
            .expect("la lista se lee");
        let titulos: Vec<String> = lista
            .lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| l.replace(['/', '\\'], " "))
            .collect();
        const FUERA: [&str; 8] = [
            "Libros",
            "Películas",
            "Noticias",
            "Descargas",
            "Documentales",
            "Música",
            "Mis cosas",
            "2026",
        ];
        let caen: Vec<String> = titulos
            .iter()
            .enumerate()
            .filter_map(|(i, titulo)| {
                let (fuera, tipo) = (
                    FUERA[i % FUERA.len()],
                    ["pdf", "epub", "mkv", "mp3"][i / 8 % 4],
                );
                let ruta = format!("{titulo}/Parte {}/{titulo}.{tipo}", i % 20 + 1);
                torrent_vetado(Some(fuera), [Path::new(&ruta)]).then(|| format!("{fuera}/{ruta}"))
            })
            .collect();
        for (fuera, ruta) in [
            (
                "Cuentos infantiles",
                "Los tres cerditos/Los tres cerditos.pdf",
            ),
            (
                "Kids",
                "Les P'tits Loups-garous/Parte 1/Les P'tits Loups-garous.epub",
            ),
            (
                "Música para niños",
                "Canciones de cuna/03 - Duérmete niño.mp3",
            ),
            ("Pediatría", "Guías/Fimosis en niños - tratamiento.pdf"),
            ("Colorear", "3-6 años/Princesas/Lámina 12.png"),
            ("Dibujos animados", "Peppa Pig/Temporada 1/S01E12.mkv"),
            (
                "Educación",
                "Primaria/5.º curso/Educación sexual para familias.pdf",
            ),
            (
                "Peliculas infantiles",
                "Alicia en el pais de las maravillas/Alicia.avi",
            ),
        ] {
            assert!(
                !torrent_vetado(Some(fuera), [Path::new(ruta)]),
                "{fuera}/{ruta}"
            );
        }
        assert!(titulos.len() > 10_000);
        assert!(caen.is_empty(), "se paran {}: {caen:#?}", caen.len());
    }

    #[test]
    fn al_compartir_se_mira_cada_tramo_y_en_la_biblioteca_no_esconde_de_mas() {
        let base = std::env::temp_dir().join(format!("undaload-tramos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let malo = malo();
        for (caso, suyo) in [
            ("la carpeta", format!("{malo}/informe de prevención.pdf")),
            (
                "una de dentro",
                format!("Informe de prevención/{malo}/03.pdf"),
            ),
            ("el archivo", format!("noticias/{malo}.pdf")),
        ] {
            let raiz = base.join(caso);
            let ruta = raiz.join(&suyo);
            std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("se crea");
            std::fs::write(&ruta, b"x").expect("se escribe");
            assert!(admitir_del_disco(&raiz).is_err(), "{caso}, entera");
            assert!(
                admitir_del_disco(&ruta).is_err() || caso == "una de dentro",
                "{caso}, suelto"
            );
        }
        let corriente = base.join("Cuentos para niños/Alicia.epub");
        std::fs::create_dir_all(corriente.parent().expect("carpeta")).expect("se crea");
        std::fs::write(&corriente, b"x").expect("se escribe");
        assert!(admitir_del_disco(corriente.parent().expect("carpeta")).is_ok());
        assert!(!archivo_vetado(&corriente));
        let _ = std::fs::remove_dir_all(&base);
    }
}
