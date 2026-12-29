//! Lo de adultos que su título no delata: sale la misma persona, o es del mismo estudio, que en algo que ya está
//! en Adultos. Se compara el nombre propio, de dos palabras o más, que va antes de « - » o entre corchetes.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use undaload_engines::store::Elemento;
use undaload_sources::rank;

use super::{Clase, Ficha, acciones};
use crate::continuar;
use crate::formato;
use crate::state::State;

/// Palabras que van en ese sitio sin ser el nombre de nadie, ya sin tildes.
const CORRIENTES: [&str; 92] = [
    "the",
    "an",
    "of",
    "my",
    "our",
    "your",
    "new",
    "best",
    "full",
    "big",
    "one",
    "movie",
    "movies",
    "film",
    "video",
    "videos",
    "clip",
    "home",
    "season",
    "part",
    "vol",
    "volume",
    "episode",
    "chapter",
    "disc",
    "disco",
    "dvd",
    "bluray",
    "blu",
    "ray",
    "web",
    "hd",
    "uhd",
    "remastered",
    "remasterizada",
    "edition",
    "edicion",
    "extended",
    "extendida",
    "director",
    "directors",
    "cut",
    "final",
    "version",
    "dual",
    "audio",
    "subs",
    "subtitles",
    "subtitulos",
    "english",
    "ingles",
    "spanish",
    "latino",
    "castellano",
    "español",
    "temporada",
    "parte",
    "capitulo",
    "completa",
    "completo",
    "pelicula",
    "original",
    "nuestra",
    "nuestro",
    "boda",
    "wedding",
    "family",
    "familia",
    "cumpleaños",
    "birthday",
    "holidays",
    "vacaciones",
    "summer",
    "verano",
    "trailer",
    "concert",
    "concierto",
    "live",
    "directo",
    "official",
    "oficial",
    "music",
    "musica",
    "collection",
    "coleccion",
    "pack",
    "night",
    "noche",
    "day",
    "love",
    "amor",
    "mis",
];

/// Lo que en un nombre propio no lleva mayúscula.
const ENLACES: [&str; 9] = ["de", "del", "la", "las", "los", "von", "van", "di", "da"];

/// Lo que junta varios nombres.
const JUNTAN: [&str; 7] = [",", "&", "+", " and ", " with ", " y ", " con "];

/// Los que hay que llevar a Adultos. Lo que la persona haya sacado de allí no vuelve, y su nombre deja de contar.
pub fn a_adultos(fichas: &[Ficha], raices: &[PathBuf]) -> Vec<i64> {
    // Solo cuenta lo que consta: lo que se llevó por parecerse no arrastra a otros.
    let mut suyos: HashSet<String> = fichas
        .iter()
        .filter(|f| f.adulta && !f.e.adulto_deducido && f.e.tirado == 0)
        .filter(|f| !es_parodia(f))
        .flat_map(|f| nombres(f, raices, true))
        .collect();
    if suyos.is_empty() {
        return Vec::new();
    }
    let mut dudosos: Vec<(&Ficha, Vec<String>)> = Vec::new();
    for f in fichas
        .iter()
        .filter(|f| !f.adulta && f.e.tirado == 0 && !f.de_servidor())
    {
        let mut comunes = nombres(f, raices, false);
        comunes.retain(|n| suyos.contains(n));
        if comunes.is_empty() {
            continue;
        }
        if puede_serlo(f) {
            dudosos.push((f, comunes));
        } else {
            // También es quien canta, quien escribe o una serie: el nombre no dice nada.
            for n in &comunes {
                suyos.remove(n);
            }
        }
    }
    dudosos
        .into_iter()
        .filter_map(|(f, mut comunes)| {
            comunes.retain(|n| suyos.contains(n));
            // Con título y año es una película publicada: hace falta también el estudio.
            let conocida = continuar::identificar(&f.e.ruta).conocida();
            (comunes.len() > usize::from(conocida)).then_some(f.e.id)
        })
        .collect()
}

/// ¿Es de lo que puede ser para adultos sin decirlo, y nadie ha dicho que no lo es?
fn puede_serlo(f: &Ficha) -> bool {
    f.e.adulto.is_none()
        && matches!(
            f.l.clase,
            Clase::Peliculas | Clase::Videos | Clase::Imagenes | Clase::Otros
        )
}

/// Una parodia lleva el nombre de lo que imita.
fn es_parodia(f: &Ficha) -> bool {
    let nombre = f.e.ruta.file_name().unwrap_or_default().to_string_lossy();
    let llano = formato::llano(&nombre);
    ["parody", "parodia"].iter().any(|p| llano.contains(p))
}

/// Los de un archivo: los de su nombre y los de la carpeta en la que vino.
fn nombres(f: &Ficha, raices: &[PathBuf], con_mayusculas: bool) -> Vec<String> {
    let Elemento { ruta, paquete, .. } = &f.e;
    let suyo = if *paquete {
        ruta.file_name()
    } else {
        ruta.file_stem()
    };
    let carpeta = ruta
        .parent()
        .filter(|c| !raices.iter().any(|r| r == c))
        .and_then(|c| c.file_name());
    let mut todos: Vec<String> = Vec::new();
    for texto in suyo.into_iter().chain(carpeta) {
        for n in propios(&texto.to_string_lossy(), con_mayusculas) {
            if !todos.contains(&n) {
                todos.push(n);
            }
        }
    }
    todos
}

/// Los nombres propios que un título lleva delante o entre corchetes.
fn propios(titulo: &str, con_mayusculas: bool) -> Vec<String> {
    let mut titulo = titulo.replace('_', " ").replace(['–', '—'], "-");
    if !titulo.contains(' ') {
        titulo = titulo.replace('.', " ");
    }
    let mut trozos: Vec<String> = Vec::new();
    let mut fuera = String::new();
    for (i, parte) in titulo.split('[').enumerate() {
        match parte.split_once(']') {
            Some((dentro, detras)) if i > 0 => {
                trozos.push(dentro.to_owned());
                fuera.push_str(detras);
            }
            _ => fuera.push_str(parte),
        }
    }
    // Lo último es cómo se llama, no quién sale.
    let partes: Vec<&str> = fuera.split(" - ").collect();
    let delante = &partes[..partes.len() - 1];
    trozos.extend(delante.iter().map(|p| (*p).to_owned()));
    for junta in JUNTAN {
        trozos = trozos
            .iter()
            .flat_map(|t| t.split(junta).map(str::to_owned))
            .collect();
    }
    trozos
        .iter()
        .filter_map(|t| propio(t, con_mayusculas))
        .collect()
}

/// Un nombre propio de dos a cuatro palabras, sin tildes ni mayúsculas para compararlo.
fn propio(trozo: &str, con_mayusculas: bool) -> Option<String> {
    let palabras: Vec<&str> = trozo.split_whitespace().collect();
    let llanas: Vec<String> = palabras.iter().map(|p| formato::llano(p)).collect();
    let de_letras = |p: &str| {
        p.chars().any(char::is_alphabetic)
            && p.chars().all(|c| c.is_alphabetic() || ".'’-".contains(c))
    };
    let vale = palabras.iter().zip(&llanas).all(|(p, llana)| {
        let escrita = !con_mayusculas
            || ENLACES.contains(&llana.as_str())
            || p.chars().next().is_some_and(char::is_uppercase);
        de_letras(p) && escrita && !CORRIENTES.contains(&llana.as_str())
    });
    let propias = llanas
        .iter()
        .filter(|p| p.chars().count() > 1 && !ENLACES.contains(&p.as_str()))
        .count();
    let nombre = llanas.join(" ");
    (vale && propias >= 2 && palabras.len() <= 4 && !rank::insinua_adultos(&nombre))
        .then_some(nombre)
}

/// Los que acaban de ir a Adultos sin que nadie lo dijera, comparando lo que había con lo que llega.
pub(super) fn recien_llevados(s: &State, llegan: &[Arc<Ficha>]) -> Vec<i64> {
    llegan
        .iter()
        .filter(|f| f.e.adulto_deducido && f.e.tirado == 0)
        .filter(|f| {
            let antes = s.biblioteca.ficha(f.e.id);
            antes.is_none_or(|a| !a.adulta && a.e.adulto.is_none())
        })
        .map(|f| f.e.id)
        .collect()
}

/// Lo dice una vez. Deshacerlo es decir que no lo son: así no vuelven a ir por lo mismo.
pub(crate) fn avisar(s: &mut State, ids: &[i64]) {
    if ids.is_empty() {
        return;
    }
    let antes = ids.iter().map(|id| (*id, Some(false))).collect();
    acciones::apilar(s, acciones::Vuelta::Adultos(antes));
    continuar::ensuciar(s);
    let dicho = match ids.len() {
        1 => t!("1 archivo se ha llevado a Adultos").to_owned(),
        n => tf!("{n} archivos se han llevado a Adultos"),
    };
    let detalle = t!("Siguen en su carpeta: solo cambia dónde se ven").to_owned();
    s.avisar_con_vuelta(dicho, detalle);
}

#[cfg(test)]
mod pruebas;
