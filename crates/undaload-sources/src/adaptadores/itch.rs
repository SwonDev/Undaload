//! itch.io por su RSS documentado (`https://itch.io/docs/api/overview`): juegos gratuitos cuyo autor
//! dice que son para Mac. No hay búsqueda por RSS y su `robots.txt` no admite la de la web, así que se
//! pregunta por etiquetas y se miran las listas de los más populares.
//!
//! De aquí no se baja nada: se abre la ficha del autor.

use crate::caratulas;
use crate::category::Category;
use crate::hit::SearchHit;
use crate::idioma::Idioma;
use crate::juego::{Encaje, Juego, Permiso};
use crate::source::SourceKind;

use super::comunes::{contiene_todos, fecha, resultado};
use super::rss::{RssItem, rss_items};

/// Cómo se dice en su web lo que aquí se pide en español. El primero es la etiqueta.
const ETIQUETAS: [(&str, &[&str]); 24] = [
    ("action", &["accion"]),
    ("adventure", &["aventura", "aventuras"]),
    (
        "point-and-click",
        &["aventura grafica", "aventuras graficas"],
    ),
    ("visual-novel", &["novela visual", "novelas visuales"]),
    ("puzzle", &["puzle", "puzles", "rompecabezas"]),
    ("platformer", &["plataformas"]),
    ("horror", &["terror", "miedo"]),
    ("strategy", &["estrategia"]),
    ("role-playing", &["rol", "rpg"]),
    ("shooter", &["disparos", "tiros"]),
    ("simulation", &["simulacion", "simulador"]),
    ("racing", &["carreras", "coches"]),
    ("sports", &["deportes", "deporte"]),
    ("card-game", &["cartas"]),
    ("educational", &["educativo", "educativos"]),
    ("rhythm", &["ritmo"]),
    ("fighting", &["lucha", "peleas"]),
    ("roguelike", &["roguelike", "mazmorras"]),
    ("multiplayer", &["multijugador"]),
    ("tower-defense", &["defensa de torres"]),
    ("open-source", &["codigo abierto", "libre", "libres"]),
    ("retro", &["retro", "clasico", "clasicos"]),
    ("farming", &["granja", "granjas"]),
    ("space", &["espacio", "naves"]),
];

/// Sus géneros, dichos en español.
const GENEROS: [(&str, &str); 20] = [
    ("Action", "Acción"),
    ("Adventure", "Aventura"),
    ("Card Game", "Cartas"),
    ("Educational", "Educativo"),
    ("Fighting", "Lucha"),
    ("Interactive Fiction", "Ficción interactiva"),
    ("Platformer", "Plataformas"),
    ("Puzzle", "Puzles"),
    ("Racing", "Carreras"),
    ("Rhythm", "Juego de ritmo"),
    ("Role Playing", "Rol"),
    ("Shooter", "Disparos"),
    ("Simulation", "Simulación"),
    ("Sports", "Deportes"),
    ("Strategy", "Estrategia"),
    ("Survival", "Supervivencia"),
    ("Visual Novel", "Novela visual"),
    ("Tool", "Herramienta"),
    ("Book", "Libro"),
    ("Physical game", "Juego de mesa"),
];

fn llano(texto: &str) -> String {
    crate::rank::plegar(texto).to_lowercase()
}

/// La etiqueta de lo que se pide: la conocida, o las propias palabras.
fn etiqueta(texto: &str) -> Option<String> {
    let pedido = llano(texto.trim());
    if let Some((etiqueta, _)) = ETIQUETAS.iter().find(|(e, n)| {
        n.contains(&pedido.as_str()) || e.replace('-', " ") == pedido.replace('-', " ")
    }) {
        return Some((*etiqueta).to_owned());
    }
    let palabras: Vec<&str> = pedido
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    let junta = palabras.join("-");
    (!junta.is_empty() && junta.len() <= 40).then_some(junta)
}

/// Lo que se le pide: lo que lleva esa etiqueta y, para encontrar un juego por su nombre, los más
/// populares, en español y en general.
pub(crate) fn rutas(texto: &str) -> Vec<String> {
    let mut rutas = Vec::new();
    if let Some(e) = etiqueta(texto) {
        rutas.push(format!("/games/free/lang-es/platform-osx/tag-{e}.xml"));
        rutas.push(format!("/games/free/platform-osx/tag-{e}.xml"));
    }
    rutas.push("/games/free/lang-es/platform-osx.xml".to_owned());
    rutas.push("/games/free/platform-osx.xml".to_owned());
    rutas.push("/games/free/platform-osx.xml?page=2".to_owned());
    rutas
}

/// Lee una de sus listas. Las que son de una etiqueta valen enteras; las generales, solo lo que lleva
/// las palabras de `texto`.
pub(crate) fn parse(cuerpo: &str, texto: &str) -> Result<Vec<(SearchHit, Juego)>, String> {
    let entradas = rss_items(cuerpo).map_err(|e| format!("itch: {e}"))?;
    // La dirección de la lista va antes que sus entradas y dice de qué es.
    let canal = cuerpo
        .split("<item")
        .next()
        .and_then(|cabeza| cabeza.split_once("<link>"))
        .and_then(|(_, resto)| resto.split_once("</link>"))
        .map_or("", |(canal, _)| canal);
    // Las etiquetas que además son un género se piden igual, pero contesta con el género.
    let etiqueta = ["/tag-", "/genre-"]
        .into_iter()
        .find_map(|marca| canal.split_once(marca))
        .map(|(_, e)| e.split(['/', '?']).next().unwrap_or(e).replace('-', " "));
    let en_espanol = canal.contains("/lang-es");
    let palabras = crate::rank::palabras_clave(texto);
    Ok(entradas
        .into_iter()
        .filter_map(|e| {
            let mut leido = juego(&e, en_espanol)?;
            let resumen = e.description.split('<').next().unwrap_or_default();
            if let Some(etiqueta) = &etiqueta {
                // Por estas palabras se ha preguntado: también cuentan como suyas.
                leido.1.temas = vec![etiqueta.clone(), texto.to_owned()];
            } else if !contiene_todos(&format!("{} {resumen}", leido.0.title), &palabras) {
                return None;
            }
            Some(leido)
        })
        .collect())
}

fn juego(e: &RssItem, en_espanol: bool) -> Option<(SearchHit, Juego)> {
    let gratis = e
        .campo("price")?
        .trim_start_matches(|c: char| !c.is_ascii_digit())
        .parse::<f64>()
        .is_ok_and(|p| p == 0.0);
    let enlace = e.link.as_deref().filter(|u| es_ficha(u))?;
    if e.campo("osx") != Some("yes") || !gratis {
        return None;
    }
    let llano = e.campo("plaintitle")?;
    let titulo: String = llano
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    // «Nombre [Free] [Puzzle] [macOS]»: el género va entre corchetes.
    let genero = e
        .title
        .strip_prefix(llano)
        .unwrap_or_default()
        .split('[')
        .filter_map(|t| t.split(']').next())
        .find_map(|t| GENEROS.iter().find(|(suyo, _)| *suyo == t))
        .map(|(_, nuestro)| (*nuestro).to_owned());
    let mut hit = resultado(
        SourceKind::ItchIo,
        Category::Games,
        titulo.trim().to_owned(),
    );
    hit.source_url = Some(enlace.to_owned());
    hit.added = e.campo("pubdate").and_then(fecha);
    if en_espanol {
        hit.idioma = Idioma::Castellano;
    }
    let caratula = e
        .campo("imageurl")
        .filter(|i| caratulas::admitida(i))
        .map(str::to_owned);
    if let Some(imagen) = &caratula {
        hit.procedencia.muestras.push(imagen.clone());
    }
    let muestras_ya_presentes = hit.procedencia.muestras.clone();
    hit.procedencia.muestras.extend(
        imagenes_en_html(&e.description)
            .into_iter()
            .filter(|imagen| !muestras_ya_presentes.contains(imagen))
            .take(11),
    );
    let juego = Juego {
        caratula,
        genero,
        idioma: en_espanol.then(|| "Español".to_owned()),
        permiso: Permiso::Dado("Gratis en la página de su autor".to_owned()),
        encaje: Encaje::SegunSuAutor,
        ..Juego::default()
    };
    Some((hit, juego))
}

/// Imágenes que el RSS ya entrega en la descripción; no se abre la página del autor.
fn imagenes_en_html(html: &str) -> Vec<String> {
    let mut imagenes = Vec::new();
    let mut resto = html;
    while let Some(inicio) = resto.to_ascii_lowercase().find("<img") {
        let (_, etiqueta) = resto.split_at(inicio + 4);
        let Some(fin) = etiqueta.find('>') else {
            break;
        };
        let atributos = &etiqueta[..fin];
        for atributo in atributos.split_ascii_whitespace() {
            let Some((nombre, valor)) = atributo.split_once('=') else {
                continue;
            };
            if !nombre.eq_ignore_ascii_case("src") {
                continue;
            }
            let url = valor.trim_matches(['"', '\'', '/']);
            if caratulas::admitida(url) && !imagenes.iter().any(|anterior| anterior == url) {
                imagenes.push(url.to_owned());
            }
            break;
        }
        resto = &etiqueta[fin + 1..];
        if imagenes.len() == 12 {
            break;
        }
    }
    imagenes
}

/// ¿Es la ficha de un juego, `https://autor.itch.io/juego`?
fn es_ficha(url: &str) -> bool {
    url.strip_prefix("https://")
        .and_then(|r| r.split_once(".itch.io/"))
        .is_some_and(|(autor, juego)| {
            let vale = |s: &str| {
                !s.is_empty()
                    && s.len() <= 120
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            };
            vale(autor) && vale(juego)
        })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_capturas_del_rss_sin_abrir_la_pagina_del_juego() {
        assert_eq!(
            imagenes_en_html(
                r#"<p>juego</p><img alt="Portada" src="https://img.itch.zone/a.png"><img src='https://img.itch.zone/b.png'><img src="https://externo.example/roto.png">"#
            ),
            ["https://img.itch.zone/a.png", "https://img.itch.zone/b.png"]
        );
    }
}
