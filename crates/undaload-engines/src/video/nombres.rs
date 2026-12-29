//! Con qué nombre queda un vídeo. Se decide al pedirlo y ya no cambia: es el que se enseña y el que acaba en
//! el disco.

use super::*;
use crate::directa::MAX_BYTES_NOMBRE;

/// Las extensiones con las que puede acabar: hasta el final no se sabe cuál.
const EXTENSIONES: [&str; 17] = [
    "mp4", "mkv", "webm", "mov", "m4v", "avi", "flv", "3gp", "m4a", "mp3", "opus", "ogg", "aac",
    "wav", "flac", "mka", "alac",
];
/// Lo que se deja para ella, con su punto.
const PARA_LA_EXTENSION: usize = 5;

impl Videos {
    /// Con qué nombre, sin extensión, quedaría en `carpeta` un vídeo que se titula así: el suyo o, si ya
    /// hay otro igual o aún se está bajando, con un número detrás.
    #[must_use]
    pub fn nombre_que_queda(&self, titulo: &str, carpeta: &Path) -> String {
        let bajando: Vec<String> = bloquear(&self.interior.estado)
            .entradas
            .iter()
            .filter(|e| e.carpeta == carpeta && e.estado != EstadoDescarga::Completada)
            .map(|e| e.nombre.to_lowercase())
            .collect();
        nombre_libre(titulo, carpeta, &bajando)
    }
}

/// Cómo se llamará en el disco, sin extensión, un vídeo que se titula así, si no hay otro igual: con el mismo corte que
/// al pedirlo.
#[must_use]
pub fn nombre_anunciado(titulo: &str) -> String {
    sin_repetir(titulo, |_| false)
}

/// El nombre completo de un vídeo que se baja como un archivo suelto: el que se anuncia, con la extensión de `url`. Nada
/// si no se le ve ninguna conocida: entonces lo pone el servidor.
#[must_use]
pub fn nombre_de_archivo(titulo: &str, url: &str) -> Option<String> {
    let url = reqwest::Url::parse(url).ok()?;
    let (_, extension) = url.path().rsplit_once('.')?;
    let extension = extension.to_ascii_lowercase();
    EXTENSIONES
        .contains(&extension.as_str())
        .then(|| format!("{}.{extension}", nombre_anunciado(titulo)))
}

/// Como [`Videos::nombre_que_queda`], con los nombres en minúsculas de lo que aún se baja a esa carpeta.
pub(crate) fn nombre_libre(titulo: &str, carpeta: &Path, bajando: &[String]) -> String {
    sin_repetir(titulo, |nombre| {
        bajando.contains(&nombre.to_lowercase()) || en_el_disco(carpeta, nombre)
    })
}

/// ¿Hay ya en la carpeta un vídeo o un sonido que se llama así? Lo dice el disco: él sabe qué nombres son el
/// mismo aunque cambien las mayúsculas o las tildes.
pub(crate) fn en_el_disco(carpeta: &Path, nombre: &str) -> bool {
    EXTENSIONES.iter().any(|extension| {
        carpeta
            .join(format!("{nombre}.{extension}"))
            .symlink_metadata()
            .is_ok()
    })
}

/// El nombre de archivo de ese título o, si está cogido, con un número detrás.
pub(super) fn sin_repetir(titulo: &str, cogido: impl Fn(&str) -> bool) -> String {
    let nombre = nombre_de_obra(titulo);
    let con = |detras: &str| {
        let cabe = MAX_BYTES_NOMBRE - PARA_LA_EXTENSION - detras.len();
        let corte = nombre.floor_char_boundary(cabe);
        format!("{}{detras}", nombre[..corte].trim_end_matches(['.', ' ']))
    };
    std::iter::once(String::new())
        .chain((2..10_000).map(|n| format!("-{n}")))
        .map(|detras| con(&detras))
        .find(|n| !cogido(n))
        .unwrap_or_else(|| con(""))
}
