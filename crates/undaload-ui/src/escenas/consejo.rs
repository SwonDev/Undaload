//! El asistente aconsejando, con lo que encontró de verdad una noche de prueba.

use undaload_brain::assistant::Category as Clase;
use undaload_brain::consejo::{Idea, Pedido};
use undaload_sources::category::Category;
use undaload_sources::juego::{Encaje, Juego, Permiso};
use undaload_sources::source::SourceKind;

use super::resultado;
use crate::consejo::{self, EnMac, Hallada};
use crate::state::State;

const JUEGOS: [(&str, u16, &str, &str, &str, u64); 6] = [
    (
        "0 A.D.",
        2009,
        "Wildfire Games",
        "Estrategia en tiempo real con civilizaciones antiguas: griegos, celtas y persas.",
        "0 A.D. 0.28.0 - macOS (aarch64)",
        1,
    ),
    (
        "The Battle for Wesnoth",
        2003,
        "Equipo de Wesnoth",
        "Estrategia por turnos de fantasía, con campañas largas y multijugador.",
        "The Battle for Wesnoth 1.19.31 - macOS (amd64)",
        0,
    ),
    (
        "Warzone 2100",
        1999,
        "Pumpkin Studios",
        "Guerra futurista en la que diseñas tus propias unidades.",
        "Warzone 2100 4.7.0 - macOS (amd64)",
        0,
    ),
    (
        "OpenTTD",
        2004,
        "Equipo de OpenTTD",
        "Montas una empresa de transporte y la haces crecer. A largo plazo engancha mucho.",
        "OpenTTD 16.0 - macOS (amd64)",
        0,
    ),
    (
        "FreeCol",
        2003,
        "Equipo de FreeCol",
        "Colonizas América por turnos, con diplomacia y combate.",
        "freecol 1.2.0 - macOS (Intel) (x86_64)",
        0,
    ),
    (
        "simutrans",
        1999,
        "Equipo de Simutrans",
        "Trenes, barcos y ciudades que crecen con lo que transportas.",
        "simutrans 125-0-1 - macOS (Apple Silicon) (aarch64)",
        0,
    ),
];

fn juegos() -> Vec<Hallada> {
    let uno = |(titulo, año, de, porque, archivo, gib): &(&str, u16, &str, &str, &str, u64)| {
        let mut r = resultado(archivo, SourceKind::FossTorrents, Category::Games, *gib, 0);
        r.hit.seeders = None;
        r.juego = Some(Juego {
            encaje: Encaje::SegunSuAutor,
            permiso: Permiso::Dado("Libre, según FOSS Torrents".to_owned()),
            ..Juego::default()
        });
        Hallada {
            idea: idea(titulo, Some(*año), de, porque),
            resultado: r,
            en_mac: Some(if archivo.contains("Intel") {
                EnMac::FaltaRosetta
            } else {
                EnMac::Funciona
            }),
        }
    };
    JUEGOS.iter().map(uno).collect()
}

fn idea(titulo: &str, año: Option<u16>, de: &str, porque: &str) -> Idea {
    Idea {
        titulo: titulo.to_owned(),
        original: None,
        año,
        de: (!de.is_empty()).then(|| de.to_owned()),
        porque: porque.to_owned(),
    }
}

fn pedido(clase: Clase, sobre: &str) -> Pedido {
    Pedido {
        clase,
        sobre: sobre.to_owned(),
        idioma: None,
        en_ingles: Vec::new(),
    }
}

fn de_estrategia(s: &mut State, halladas: Vec<Hallada>, mirando: bool) {
    super::agente::pide(s, "Un juego de estrategia");
    let afinar = [
        "Un juego de estrategia por turnos",
        "Uno en tiempo real",
        "Uno para jugar con otra persona",
    ];
    let afinar = afinar.map(str::to_owned).to_vec();
    let que = pedido(Clase::Games, "juego de estrategia para Mac");
    consejo::muestra(s, que, halladas, afinar, mirando);
}

pub(super) fn entero(s: &mut State) {
    de_estrategia(s, juegos(), false);
}

pub(super) fn empieza(s: &mut State) {
    de_estrategia(s, Vec::new(), true);
}

pub(super) fn llegando(s: &mut State) {
    let mut van = juegos();
    van.truncate(2);
    de_estrategia(s, van, true);
}

pub(super) fn pocos(s: &mut State) {
    let mut van = juegos();
    van.truncate(1);
    de_estrategia(s, van, false);
}

pub(super) fn ninguno(s: &mut State) {
    de_estrategia(s, Vec::new(), false);
}

/// Lo más largo que puede llegar, en otra clase.
pub(super) fn largo(s: &mut State) {
    super::agente::pide(s, "algo para leer en la playa");
    let titulos = [
        (
            "Las aventuras de Huckleberry Finn y otras historias del gran río que nadie había contado enteras hasta ahora",
            Some(1884),
            "Mark Twain, con prólogo y notas de tres traductores distintos",
            "Un río, una balsa y libertad: aventura fresca y divertida, de capítulos cortos, para leer sin prisa al sol y dejarla a ratos.",
        ),
        ("Vida", None, "", ""),
    ];
    let halladas = titulos.map(|(titulo, año, de, porque)| Hallada {
        idea: idea(titulo, año, de, porque),
        resultado: resultado(titulo, SourceKind::InternetArchive, Category::Libros, 0, 3),
        en_mac: None,
    });
    let que = pedido(Clase::Books, "algo para leer en la playa");
    consejo::muestra(s, que, halladas.to_vec(), Vec::new(), false);
}
