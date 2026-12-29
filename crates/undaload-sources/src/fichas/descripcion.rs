//! Lo que dice Wikidata de una obra, en español. De lo que nadie ha descrito en español da la frase en inglés: esa no
//! se enseña ni se traduce, sino que se compone otra con lo que cuenta: «Cortometraje de animación de 2010».

use super::{Lectura, Tipo, año_en};
use crate::publicacion::nombre_llano;

/// La descripción, en español. Vacía si no se puede contar nada.
pub(super) fn en_espanol(l: &Lectura) -> String {
    if es_ingles(&l.dato) {
        match undaload_idioma::actual() {
            undaload_idioma::Idioma::Ingles => l.dato.clone(),
            // Compuesta a trozos solo se lee bien en español.
            undaload_idioma::Idioma::Chino => String::new(),
            _ => componer(l),
        }
    } else {
        l.dato.clone()
    }
}

/// ¿Está en inglés? Basta una palabra que en español no se usa, si ninguna de las que unen es española.
fn es_ingles(dato: &str) -> bool {
    const UNEN: [&str; 9] = ["de", "del", "por", "en", "y", "la", "el", "los", "las"];
    const INGLESAS: [&str; 44] = [
        "film",
        "movie",
        "short",
        "feature",
        "animated",
        "computer",
        "by",
        "the",
        "of",
        "and",
        "directed",
        "written",
        "series",
        "television",
        "tv",
        "novel",
        "book",
        "comic",
        "story",
        "play",
        "poem",
        "song",
        "single",
        "album",
        "band",
        "singer",
        "musician",
        "composer",
        "writer",
        "author",
        "game",
        "video",
        "software",
        "american",
        "british",
        "english",
        "french",
        "german",
        "italian",
        "spanish",
        "japanese",
        "from",
        "upcoming",
        "episode",
    ];
    let llano = nombre_llano(dato);
    let hay = |lista: &[&str]| llano.iter().any(|p| lista.contains(&p.as_str()));
    !hay(&UNEN) && hay(&INGLESAS)
}

/// Lo que se puede contar de una frase en inglés sin traducirla: qué es, de qué clase, de quién y de cuándo.
fn componer(l: &Lectura) -> String {
    let llano = nombre_llano(&l.dato);
    let hay = |lista: &[&str]| llano.iter().any(|p| lista.contains(&p.as_str()));
    let dibujos = hay(&["animated", "animation", "anime", "cgi", "cartoon"])
        || hay(&["generated"]) && hay(&["computer"]);
    let elegir = |pares: &[(&str, &'static str)], si_no: &'static str| {
        pares
            .iter()
            .find(|(en, _)| hay(&[en]))
            .map_or(si_no, |(_, es)| es)
    };
    let mut que = match l.tipo {
        Tipo::Pelicula => elegir(
            &[("short", "cortometraje"), ("documentary", "documental")],
            "película",
        ),
        Tipo::Saga => "serie de películas",
        Tipo::Serie if hay(&["miniseries"]) => "miniserie",
        Tipo::Serie => "serie de televisión",
        Tipo::Libro => elegir(
            &[
                ("manga", "manga"),
                ("comic", "cómic"),
                ("comics", "cómic"),
                ("novella", "novela corta"),
                ("play", "obra de teatro"),
                ("poem", "poema"),
                ("story", "relato"),
                ("novels", "serie de novelas"),
                ("novel", "novela"),
            ],
            "libro",
        ),
        Tipo::Juego => "videojuego",
        Tipo::Programa => "programa",
        Tipo::Disco => elegir(
            &[
                ("soundtrack", "banda sonora"),
                ("song", "canción"),
                ("single", "canción"),
            ],
            "disco",
        ),
        Tipo::Artista if hay(&["band", "group", "duo"]) => "grupo de música",
        Tipo::Artista => elegir(
            &[("singer", "cantante"), ("rapper", "cantante de rap")],
            "artista musical",
        ),
        Tipo::Autoria => "firma de libros",
        Tipo::Cine => elegir(
            &[
                ("actor", "actor"),
                ("actress", "actriz"),
                ("director", "director de cine"),
            ],
            "cineasta",
        ),
        Tipo::Otra => return String::new(),
    }
    .to_owned();
    if matches!(l.tipo, Tipo::Pelicula | Tipo::Serie) {
        let clase = match (dibujos, l.tipo) {
            (true, Tipo::Serie) => {
                que = "serie de animación".to_owned();
                None
            }
            (true, _) => Some("de animación"),
            _ => [
                ("horror", "de terror"),
                ("fiction", "de ciencia ficción"),
                ("comedy", "de comedia"),
                ("western", "del oeste"),
                ("war", "bélica"),
                ("thriller", "de suspense"),
            ]
            .into_iter()
            .find(|(en, _)| hay(&[en]))
            .map(|(_, es)| es)
            .filter(|es| *es != "bélica" || que == "película"),
        };
        if hay(&["silent"]) {
            que.push_str(if que == "película" { " muda" } else { " mudo" });
        }
        if let Some(clase) = clase {
            que = format!("{que} {clase}");
        }
    }
    let de_quien = quien(&l.dato);
    let cuando = año_en(&l.dato);
    match (de_quien, cuando, l.tipo) {
        (Some(q), Some(a), Tipo::Pelicula) => format!("{que} de {a}, con dirección de {q}"),
        (Some(q), None, Tipo::Pelicula) => format!("{que}, con dirección de {q}"),
        (Some(q), Some(a), _) => format!("{que} de {q}, de {a}"),
        (Some(q), None, _) => format!("{que} de {q}"),
        (None, Some(a), _) => format!("{que} de {a}"),
        (None, None, _) => que,
    }
}

/// De quién es: el nombre propio que sigue a un «by».
fn quien(dato: &str) -> Option<String> {
    let (_, detras) = dato.split_once(" by ")?;
    // El nombre acaba donde dejan de ir en mayúscula: «by Alan Parker based on…».
    let nombre: Vec<&str> = detras
        .split_whitespace()
        .take_while(|p| {
            p.starts_with(char::is_uppercase) || matches!(*p, "van" | "von" | "de" | "del" | "da")
        })
        .take(5)
        .collect();
    let nombre = nombre.join(" ");
    let nombre = nombre.trim_end_matches([',', ';', '.', ')']);
    (!nombre.is_empty()).then(|| nombre.to_owned())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn dicha(tipo: Tipo, dato: &str) -> String {
        en_espanol(&Lectura {
            id: "Q1".to_owned(),
            tipo,
            nombre: "Obra".to_owned(),
            dato: dato.to_owned(),
            tambien: None,
        })
    }

    #[test]
    fn lo_que_solo_esta_en_ingles_se_cuenta_en_español() {
        for (tipo, dato, dicho) in [
            (
                Tipo::Pelicula,
                "2010 computer-generated short film",
                "cortometraje de animación de 2010",
            ),
            (
                Tipo::Pelicula,
                "1922 silent film directed by F. W. Murnau",
                "película muda de 1922, con dirección de F. W. Murnau",
            ),
            (
                Tipo::Disco,
                "1959 song by Nina Simone",
                "canción de Nina Simone, de 1959",
            ),
            (Tipo::Artista, "German band", "grupo de música"),
            (Tipo::Serie, "anime television series", "serie de animación"),
            (Tipo::Otra, "episode of Marriage Boot Camp", ""),
        ] {
            assert_eq!(dicha(tipo, dato), dicho, "{dato}");
        }
    }

    #[test]
    fn lo_que_ya_esta_en_español_no_se_toca() {
        for dato in [
            "película de 1984 dirigida por David Lynch",
            "serie de televisión estadounidense",
            "asteroide",
            "novela de Miguel de Cervantes",
        ] {
            assert_eq!(dicha(Tipo::Pelicula, dato), dato);
        }
    }
}
