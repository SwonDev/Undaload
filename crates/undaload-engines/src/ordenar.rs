//! Pone orden en lo descargado sin tocar el original: una carpeta nueva al lado, por temporadas y
//! clases, hecha con clones de APFS. No ocupa más y el torrent se sigue compartiendo igual.

use std::fs::File;
use std::path::{Path, PathBuf};

use undaload_sources::hit::parse_quality;

use crate::Result;
use crate::dentro;
use crate::directa::sanear_nombre;
use crate::fallos::{Sirve, con_arreglo};
use crate::formatos::{self, Familia};
use crate::politica::TipoArchivo;
use crate::restos::es_resto;

/// Más archivos que esto no son una serie ni un disco: ordenarlos a ciegas estorba.
const MAX_ARCHIVOS: usize = 20_000;
const MAX_HONDO: usize = 12;

const IMAGEN: [&str; 7] = ["jpg", "jpeg", "png", "gif", "webp", "heic", "tif"];
const LIBRO: [&str; 6] = ["pdf", "epub", "mobi", "azw3", "cbz", "cbr"];

pub(crate) fn extension(ruta: &Path) -> String {
    ruta.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

pub(crate) fn es_video(ruta: &Path) -> bool {
    formatos::es(&extension(ruta), &[Familia::Video])
}

/// Un recorte de muestra o un extra, que no es lo que se quería ver.
pub(crate) fn es_extra(ruta: &Path) -> bool {
    ruta.components().any(|c| {
        c.as_os_str()
            .to_string_lossy()
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .any(|p| matches!(p, "sample" | "muestra" | "extras" | "extra" | "featurettes"))
    })
}

/// Clona un archivo o una carpeta entera, ya abiertos. `destino` no puede existir.
///
/// # Errors
/// Si el disco no sabe clonar: copiar ocuparía el doble, y no es lo que se ha pedido.
pub(crate) fn clonar(origen: &File, destino: &Path) -> Result<()> {
    dentro::clonar(origen, destino).map_err(|error| match error.raw_os_error() {
        Some(libc::ENOTSUP | libc::EXDEV) => {
            "ese disco no permite hacerlo sin ocupar el doble".into()
        }
        _ => crate::fallos::causa(&error).into(),
    })
}

/// Una ruta libre en `carpeta` para ese nombre, con un número detrás si está cogido.
pub(crate) fn libre(carpeta: &Path, nombre: &str) -> PathBuf {
    let directa = carpeta.join(nombre);
    if directa.symlink_metadata().is_err() {
        return directa;
    }
    let ruta = Path::new(nombre);
    let base = ruta.file_stem().unwrap_or_default().to_string_lossy();
    let punto = ruta
        .extension()
        .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
    (2..)
        .map(|n| carpeta.join(format!("{base} {n}{punto}")))
        .find(|r| r.symlink_metadata().is_err())
        .unwrap_or(directa)
}

/// Una copia de `ruta` con otro nombre, a su lado y sin ocupar más. Conserva la extensión.
///
/// # Errors
/// Si el nombre no vale o el disco no sabe clonar.
pub fn copia_con_nombre(ruta: &Path, nombre: &str) -> Result<PathBuf> {
    let carpeta = ruta.parent().ok_or("no tiene carpeta")?;
    let destino = libre(carpeta, &con_su_extension(ruta, nombre)?);
    clonar(&dentro::abrir_suelto(ruta)?, &destino)?;
    Ok(destino)
}

/// Junta esos archivos en una carpeta nueva con ese nombre, al lado del primero. Los originales no se tocan ni se ocupa más.
///
/// # Errors
/// Si el nombre no vale, no se puede escribir ahí o el disco no sabe clonar. En ese caso no queda nada a medias.
pub fn juntar(archivos: &[PathBuf], nombre: &str) -> Result<PathBuf> {
    let al_lado = archivos.first().and_then(|a| a.parent());
    let al_lado = al_lado.ok_or("no tiene carpeta")?;
    let limpio = crate::directa::nombre_elegido(nombre)
        .ok_or_else(|| con_arreglo(Sirve::AMano, "ese nombre no vale para una carpeta"))?;
    let carpeta = libre(al_lado, &limpio);
    // Una carpeta llamada «x.app» se abriría como un programa.
    if TipoArchivo::de(&carpeta).alto_riesgo() {
        return Err(con_arreglo(
            Sirve::AMano,
            "con ese nombre macOS lo abriría como un programa",
        ));
    }
    std::fs::create_dir(&carpeta).map_err(|e| crate::fallos::causa(&e))?;
    let clonados = archivos.iter().try_for_each(|a| {
        let suyo = a.file_name().ok_or("no tiene nombre")?.to_string_lossy();
        clonar(&dentro::abrir_suelto(a)?, &libre(&carpeta, &suyo))
    });
    if let Err(e) = clonados {
        // Es de ahora mismo, y dentro solo hay clones.
        let _ = std::fs::remove_dir_all(&carpeta);
        return Err(e);
    }
    Ok(carpeta)
}

/// Cambia el nombre de algo que hizo la app, en su carpeta y sin pisar nada. Conserva la extensión.
///
/// # Errors
/// Si el nombre no vale o el disco no deja.
pub fn cambiar_nombre(ruta: &Path, nombre: &str) -> Result<PathBuf> {
    let carpeta = ruta.parent().ok_or("no tiene carpeta")?;
    let nombre = con_su_extension(ruta, nombre)?;
    Ok(crate::biblioteca::mover_a_libre(ruta, carpeta, &nombre)?)
}

/// El nombre pedido, saneado y con la extensión que ya tenía: cambiarla haría que otra app lo
/// abriera como lo que no es.
pub(crate) fn con_su_extension(ruta: &Path, nombre: &str) -> Result<String> {
    let limpio = crate::directa::nombre_elegido(nombre)
        .ok_or_else(|| con_arreglo(Sirve::AMano, "ese nombre no vale para un archivo"))?;
    let suya = extension(ruta);
    let carpeta = ruta.is_dir() && !undaload_sistema::es_app(ruta);
    let nuevo = if carpeta || suya.is_empty() || extension(Path::new(&limpio)) == suya {
        limpio
    } else {
        sanear_nombre(&format!("{limpio}.{suya}"))
    };
    // Una carpeta llamada «x.app» o un texto llamado «x.command» se abrirían como programas.
    if TipoArchivo::de(Path::new(&nuevo)).alto_riesgo() && !TipoArchivo::de(ruta).alto_riesgo() {
        return Err(con_arreglo(
            Sirve::AMano,
            "con ese nombre macOS lo abriría como un programa",
        ));
    }
    Ok(nuevo)
}

/// Qué subcarpeta le toca a un archivo.
fn sitio(relativa: &Path) -> PathBuf {
    let nombre = relativa.file_name().unwrap_or_default().to_string_lossy();
    let ext = extension(relativa);
    let ext = ext.as_str();
    let suelto = |carpeta: &str| Path::new(carpeta).join(&*nombre);
    // Lo que ya venía en carpetas las conserva: un disco doble no se mezcla.
    let entero = |carpeta: &str| Path::new(carpeta).join(relativa);
    let subtitulos = ext == "idx" || crate::sueltos::EXTENSIONES.contains(&ext);
    if formatos::es(ext, &[Familia::Video]) || subtitulos {
        if es_extra(relativa) {
            return suelto("Extras");
        }
        let temporada = parse_quality(&nombre)
            .season
            .filter(|t| (0..=99).contains(t));
        return match temporada {
            Some(t) => suelto(&format!("Temporada {t:02}")),
            None => suelto("Vídeos"),
        };
    }
    if formatos::es(ext, &[Familia::Musica])
        || ext == "cue"
        || matches!(ext, "m3u" | "m3u8" | "pls" | "xspf")
    {
        return entero("Música");
    }
    if IMAGEN.contains(&ext) {
        return entero("Imágenes");
    }
    if LIBRO.contains(&ext) {
        return entero("Libros");
    }
    match TipoArchivo::de(relativa) {
        TipoArchivo::Instalador => entero("Programas"),
        TipoArchivo::Archivo => entero("Comprimidos"),
        TipoArchivo::Documento => entero("Documentos"),
        _ => entero("Otros"),
    }
}

/// Deja al lado de `carpeta` otra con lo mismo ordenado por temporadas y clases. `None` si ya lo
/// está.
///
/// # Errors
/// Si es un solo archivo, son demasiados o el disco no sabe clonar.
pub fn ordenar(carpeta: &Path) -> Result<Option<PathBuf>> {
    if !carpeta.symlink_metadata()?.is_dir() {
        return Err(con_arreglo(
            Sirve::AMano,
            "es un solo archivo: no hay nada que ordenar",
        ));
    }
    let raiz = dentro::raiz(carpeta)?;
    let mut archivos = Vec::new();
    recorrer(&raiz, &raiz, 0, &mut archivos)?;
    let padre = carpeta.parent().ok_or("no tiene carpeta")?;
    let nombre = carpeta.file_name().unwrap_or_default().to_string_lossy();
    en_otra(&raiz, archivos, padre, &nombre)
}

/// Como [`ordenar`], solo con `archivos`, que están sueltos en `carpeta` con cosas de otros. La carpeta nueva
/// queda dentro de ella y se llama como `nombre`.
///
/// # Errors
/// Como [`ordenar`], y si alguno no está en `carpeta`.
pub fn ordenar_sueltos(
    carpeta: &Path,
    archivos: &[PathBuf],
    nombre: &str,
) -> Result<Option<PathBuf>> {
    let raiz = dentro::raiz(carpeta)?;
    let suyos = archivos
        .iter()
        .map(|a| Ok(a.strip_prefix(carpeta)?.to_owned()))
        .collect::<Result<Vec<_>>>()?;
    en_otra(&raiz, suyos, carpeta, nombre)
}

fn en_otra(
    raiz: &Path,
    mut archivos: Vec<PathBuf>,
    padre: &Path,
    nombre: &str,
) -> Result<Option<PathBuf>> {
    archivos.sort();
    let sitios: Vec<PathBuf> = archivos.iter().map(|a| sitio(a)).collect();
    let clase = |r: &PathBuf| r.components().next().map(|c| c.as_os_str().to_owned());
    let primera = sitios.first().and_then(clase).ok_or("está vacía")?;
    // Una sola clase, o ya en su sitio: otra carpeta igual solo estorbaría.
    if sitios.iter().all(|s| clase(s).as_ref() == Some(&primera)) || sitios == archivos {
        return Ok(None);
    }
    // Se prepara escondida y aparece entera. Con nombre propio: dos a la vez se mezclarían.
    let trabajo = padre.join(format!(
        ".undaload-ordenar-{}-{}",
        std::process::id(),
        crate::emision::token_aleatorio()?
    ));
    std::fs::create_dir(&trabajo)?;
    let hecha = archivos.iter().zip(&sitios).try_for_each(|(de, a)| {
        let a = trabajo.join(a);
        let suya = a.parent().unwrap_or(&trabajo);
        std::fs::create_dir_all(suya)?;
        let nombre = a.file_name().unwrap_or_default().to_string_lossy();
        clonar(&dentro::abrir(raiz, &raiz.join(de))?, &libre(suya, &nombre))
    });
    let nombre = format!("{nombre} (ordenada)");
    hecha
        .and_then(|()| Ok(crate::biblioteca::mover_a_libre(&trabajo, padre, &nombre)?))
        .map(Some)
        .inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&trabajo);
        })
}

/// Los archivos de dentro, por su ruta relativa. Una app cuenta como uno: por dentro no se toca. Los
/// enlaces, lo escondido y los restos de lo que se quitó se quedan fuera.
fn recorrer(raiz: &Path, carpeta: &Path, hondo: usize, salida: &mut Vec<PathBuf>) -> Result<()> {
    for entrada in std::fs::read_dir(carpeta)? {
        let entrada = entrada?;
        // No sigue enlaces.
        let datos = entrada.metadata()?;
        if entrada.file_name().to_string_lossy().starts_with('.') || es_resto(&datos) {
            continue;
        }
        let ruta = entrada.path();
        if datos.is_dir() && !undaload_sistema::es_app(&ruta) {
            if hondo >= MAX_HONDO {
                return Err("tiene demasiadas carpetas dentro".into());
            }
            recorrer(raiz, &ruta, hondo + 1, salida)?;
        } else if datos.is_file() || datos.is_dir() {
            if salida.len() >= MAX_ARCHIVOS {
                return Err("tiene demasiados archivos".into());
            }
            salida.push(ruta.strip_prefix(raiz)?.to_owned());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt as _;

    fn base(que: &str) -> PathBuf {
        let b = std::env::temp_dir().join(format!("undaload-ordenar-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).unwrap();
        b.canonicalize().unwrap()
    }

    fn poner(raiz: &Path, archivos: &[&str]) {
        for a in archivos {
            let r = raiz.join(a);
            std::fs::create_dir_all(r.parent().unwrap()).unwrap();
            std::fs::write(r, a).unwrap();
        }
    }

    fn hay(raiz: &Path) -> Vec<String> {
        let mut v = Vec::new();
        recorrer(raiz, raiz, 0, &mut v).unwrap();
        v.sort();
        v.iter().map(|r| r.display().to_string()).collect()
    }

    #[test]
    fn unos_cuantos_se_juntan_en_una_carpeta_y_los_suyos_siguen_donde_estaban() {
        let b = base("juntar");
        poner(
            &b,
            &["a/uno.txt", "a/dos.txt", "b/uno.txt", "a/Viaje/nada.txt"],
        );
        let elegidos = ["a/uno.txt", "a/dos.txt", "b/uno.txt"].map(|a| b.join(a));
        let carpeta = juntar(&elegidos, "Viaje").expect("juntos");
        assert_eq!(carpeta, b.join("a/Viaje 2"), "no pisa la que había");
        assert_eq!(hay(&carpeta), ["dos.txt", "uno 2.txt", "uno.txt"]);
        assert!(elegidos.iter().all(|a| a.is_file()));
        // Si falta uno no queda una carpeta a medias.
        let falta = [b.join("a/uno.txt"), b.join("a/no está.txt")];
        assert!(juntar(&falta, "Otra").is_err() && !b.join("a/Otra").exists());
        assert!(juntar(&elegidos, "///").is_err());
        assert!(juntar(&elegidos, "Juego.app").is_err());
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn una_serie_queda_por_temporadas_y_la_original_sigue_igual() {
        let b = base("serie");
        let serie = b.join("La serie");
        let suyos = [
            "Serie.S01E01.1080p.mkv",
            "Serie.S01E01.1080p.srt",
            "Serie.S02E03.mkv",
            "Sample/serie.sample.mkv",
            "caratula.jpg",
            "leeme.txt",
        ];
        poner(&serie, &suyos);
        std::os::unix::fs::symlink("/etc/passwd", serie.join("enlace.txt")).unwrap();
        std::fs::write(serie.join(".oculto"), "x").unwrap();
        let antes = hay(&serie);
        let hecha = ordenar(&serie).unwrap().unwrap();
        assert_eq!(hecha, b.join("La serie (ordenada)"));
        assert_eq!(
            hay(&hecha),
            [
                "Documentos/leeme.txt",
                "Extras/serie.sample.mkv",
                "Imágenes/caratula.jpg",
                "Temporada 01/Serie.S01E01.1080p.mkv",
                "Temporada 01/Serie.S01E01.1080p.srt",
                "Temporada 02/Serie.S02E03.mkv",
            ]
        );
        assert_eq!(hay(&serie), antes);
        let (a, z) = (
            serie.join(suyos[0]).metadata().unwrap(),
            hecha
                .join("Temporada 01/Serie.S01E01.1080p.mkv")
                .metadata()
                .unwrap(),
        );
        assert_ne!(a.ino(), z.ino(), "cambiar una no cambia la otra");
        // Otra vez no pisa la primera.
        assert_eq!(
            ordenar(&serie).unwrap(),
            Some(b.join("La serie (ordenada) 2"))
        );
        assert_eq!(std::fs::read_dir(&b).unwrap().count(), 3, "sin restos");
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn lo_que_no_hay_que_ordenar_se_dice() {
        let b = base("disco");
        let disco = b.join("Disco");
        poner(&disco, &["CD1/01.flac", "CD2/01.flac"]);
        assert_eq!(ordenar(&disco).unwrap(), None);
        assert!(ordenar(&disco.join("CD1/01.flac")).is_err());
        assert!(ordenar(&b.join("no está")).is_err());
        // Con la carátula al lado, los dos discos no se mezclan.
        poner(&disco, &["portada.png"]);
        let hecha = ordenar(&disco).unwrap().unwrap();
        assert_eq!(
            hay(&hecha),
            [
                "Imágenes/portada.png",
                "Música/CD1/01.flac",
                "Música/CD2/01.flac"
            ]
        );
        let _ = std::fs::remove_dir_all(b);
    }

    /// Un torrent que se guardó suelto en una carpeta compartida: se ordena lo suyo y nada más.
    #[test]
    fn de_una_carpeta_con_cosas_de_otros_solo_se_ordena_lo_suyo() {
        let b = base("sueltos");
        let compartida = b.join("Descargas");
        poner(
            &compartida,
            &["Serie.S01E01.mkv", "leeme.txt", "declaración.pdf"],
        );
        let suyos = ["Serie.S01E01.mkv", "leeme.txt"].map(|a| compartida.join(a));
        let hecha = ordenar_sueltos(&compartida, &suyos, "La serie")
            .unwrap()
            .unwrap();
        assert_eq!(hecha, compartida.join("La serie (ordenada)"));
        let dentro = hay(&hecha);
        assert_eq!(dentro.len(), 2, "{dentro:?}");
        assert!(!dentro.iter().any(|a| a.contains("declaración")));
        assert!(ordenar_sueltos(&compartida, &["/etc/passwd".into()], "x").is_err());
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn una_copia_con_otro_nombre_conserva_la_extension_y_no_pisa() {
        let b = base("copia-con-nombre");
        poner(&b, &["x264-grupo.mkv", "Metrópolis.mkv"]);
        let copia = copia_con_nombre(&b.join("x264-grupo.mkv"), "Metrópolis").unwrap();
        assert_eq!(copia, b.join("Metrópolis 2.mkv"));
        assert_eq!(std::fs::read_to_string(copia).unwrap(), "x264-grupo.mkv");
        // Ni se sale de su carpeta ni pasa a ser un programa.
        let copia = copia_con_nombre(&b.join("x264-grupo.mkv"), "../../fuera.app").unwrap();
        assert_eq!(copia.parent(), Some(b.as_path()));
        assert_eq!(extension(&copia), "mkv");
        assert!(copia_con_nombre(&b.join("x264-grupo.mkv"), "..").is_err());
        // Ni una carpeta ni un archivo sin extensión se hacen pasar por un programa.
        poner(&b, &["carpeta/x.txt", "suelto"]);
        for (que, nombre) in [("carpeta", "Fotos.app"), ("suelto", "abre.command")] {
            let e = copia_con_nombre(&b.join(que), nombre).unwrap_err();
            assert!(e.to_string().contains("programa"), "{que}: {e}");
        }
        assert!(copia_con_nombre(&b.join("carpeta"), "Fotos 2.0").is_ok());
        let _ = std::fs::remove_dir_all(b);
    }

    /// Cambiar un nombre no pisa otro archivo, no lo saca de su carpeta ni lo convierte en un programa.
    #[test]
    fn cambiar_un_nombre_no_pisa_ni_saca_nada() {
        let b = base("nombre");
        poner(&b, &["a.txt", "b.txt", "nota.txt"]);
        let fin = cambiar_nombre(&b.join("a.txt"), "b").unwrap();
        assert_ne!(fin, b.join("b.txt"));
        assert_eq!(std::fs::read_to_string(b.join("b.txt")).unwrap(), "b.txt");
        assert_eq!(std::fs::read_to_string(&fin).unwrap(), "a.txt");
        let fuera = b.parent().unwrap().join("escapa.txt");
        if let Ok(fin) = cambiar_nombre(&b.join("nota.txt"), "../escapa") {
            assert_eq!(fin.parent(), Some(b.as_path()));
            std::fs::rename(fin, b.join("nota.txt")).unwrap();
        }
        assert!(!fuera.exists());
        for malo in ["", "  ", "..", "/"] {
            assert!(
                cambiar_nombre(&b.join("nota.txt"), malo).is_err(),
                "{malo:?}"
            );
        }
        // Se queda con su extensión: no se vuelve algo que se ejecuta.
        let fin = cambiar_nombre(&b.join("nota.txt"), "nota.command").unwrap();
        assert_eq!(extension(&fin), "txt");
        std::fs::remove_dir_all(b).unwrap();
    }
}
