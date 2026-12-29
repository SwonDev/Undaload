//! La biblioteca de Apple Music, del archivo que da la propia app. De la suya no se abre nada.

use std::fs::File;
use std::io::{BufReader, Read as _};
use std::path::Path;

use undaload_etiquetas::{es_de_apple, leer_de_apple};
use undaload_sources::adaptadores::fecha;

use super::{App, Cancion, DeUna, ListaDeMusica};
use crate::Result;

/// ¿Es una lista de propiedades de Apple? Se mira su principio.
pub(super) fn lo_es(ruta: &Path) -> bool {
    let mut principio = Vec::new();
    File::open(ruta)
        .and_then(|a| a.take(1024).read_to_end(&mut principio))
        .is_ok_and(|_| es_de_apple(&principio))
}

pub(super) fn leer(ruta: &Path) -> Result<DeUna> {
    let archivo = BufReader::with_capacity(256 << 10, File::open(ruta)?);
    let hay = leer_de_apple(archivo).ok_or(t!(
        "no es una biblioteca de Apple Music, o está a medias: expórtala otra vez"
    ))?;
    let mut suyo = DeUna::nueva(App::AppleMusic);
    suyo.canciones = hay
        .canciones
        .into_iter()
        .map(|c| Cancion {
            titulo: c.titulo,
            artista: c.artista,
            duracion: c.dura as f64 / 1_000.0,
            ruta: c.ruta,
            tamano: 0,
            veces: c.veces,
            ultima: fecha(&c.ultima).unwrap_or(0),
            estrellas: c.estrellas,
            favorita: c.favorita,
        })
        .collect();
    suyo.listas = hay
        .listas
        .into_iter()
        .map(|l| ListaDeMusica {
            nombre: l.nombre,
            canciones: l.canciones,
        })
        .collect();
    suyo.carpeta = hay.carpeta;
    Ok(suyo)
}
