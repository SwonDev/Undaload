//! Lo que contesta el asistente cuando se le pide algo: que es esa y por qué, que hay dos que se llaman igual, que no está
//! o que sigue buscando.

use undaload_brain::assistant::{Category as Clase, SearchPlan};
use undaload_sources::category::Category;
use undaload_sources::fichas::{Ficha, Lectura, Tipo};
use undaload_sources::source::SourceKind;

use super::resultado;
use crate::encontrar;
use crate::rondas::{Marcha, Rondas};
use crate::state::{Busqueda, Mensaje, Pantalla, Respuesta, Resultado, Rol, State};

fn buscada(s: &mut State, dicho: &str, nombre: &str, filas: Vec<Resultado>, ficha: Option<Ficha>) {
    s.pantalla = Pantalla::Asistente;
    s.mensajes.clear();
    s.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
    let fuentes = [
        SourceKind::InternetArchive,
        SourceKind::Gutenberg,
        SourceKind::WikimediaCommons,
        SourceKind::PeerTube,
        SourceKind::DE_MUESTRA,
    ];
    s.busqueda = Some(Busqueda {
        id: 1,
        texto: nombre.to_owned(),
        fuentes: fuentes.map(|f| (f, Respuesta::Lista(filas.len()))).to_vec(),
        brutos: filas,
        ficha: ficha.map(std::sync::Arc::new),
        asentada: true,
        ..Busqueda::default()
    });
    s.mensajes.push(Mensaje {
        busqueda: Some(1),
        ..Mensaje::nuevo(Rol::Asistente, tf!("Busco «{}».", nombre))
    });
    let plan = SearchPlan {
        query: nombre.to_owned(),
        category: Clase::Other,
        language: None,
        quality: None,
        max_size_gb: None,
        open_source: false,
        install: false,
        then: Vec::new(),
    };
    encontrar::apuntar(s, Some(1), encontrar::pedido(&plan, dicho));
}

fn ya_buscado(s: &mut State) {
    if let Some(b) = &mut s.busqueda {
        b.rondas = Rondas::de_muestra(
            Marcha::Acabada,
            9,
            9,
            "Nosferatu, eine Symphonie des Grauens",
        );
    }
    s.reordenar();
    encontrar::concluir(s);
}

fn peli(titulo: &str, gib: u64, gente: u64) -> Resultado {
    resultado(
        titulo,
        SourceKind::InternetArchive,
        Category::Movies,
        gib,
        gente,
    )
}

fn nosferatus() -> Vec<Resultado> {
    vec![
        peli("Nosferatu (1922) 1080p", 3, 64),
        peli("Nosferatu (1922) 720p", 1, 21),
        peli("Nosferatu, eine Symphonie des Grauens (1922)", 2, 12),
        peli("Nosferatu (1922) DVDRip", 1, 4),
    ]
}

pub(super) fn es_esta(s: &mut State) {
    let dicho = "búscame Nosferatu, la muda, de 1922";
    buscada(s, dicho, "Nosferatu", nosferatus(), None);
    ya_buscado(s);
}

/// La misma, pulsada en una conversación de otro día: sin búsqueda detrás, su ficha va sola.
pub(super) fn ficha_de_otro_dia(s: &mut State) {
    es_esta(s);
    let elegida = s
        .mensajes
        .last()
        .and_then(|m| m.resultados.first())
        .cloned();
    s.busqueda = None;
    s.resultados.clear();
    s.reagrupar();
    if let Some(r) = elegida {
        s.abrir_ficha(&r);
    }
}

/// Con sitio, la ficha de una de las otras al lado de la conversación.
pub(super) fn ficha_al_lado(s: &mut State) {
    es_esta_y_otras(s);
    let otra = s.mensajes.last().and_then(|m| m.resultados.get(1)).cloned();
    if let Some(r) = otra {
        s.abrir_ficha(&r);
    }
}

/// Con las otras mejores a la vista.
pub(super) fn es_esta_y_otras(s: &mut State) {
    es_esta(s);
    encontrar::alternar_otras(s, 1);
}

pub(super) fn quiza(s: &mut State) {
    let filas = vec![peli("Nosferatu 1080p", 3, 64), peli("Nosferatu 720p", 1, 9)];
    buscada(s, "nosferatu de 1922", "Nosferatu", filas, None);
    ya_buscado(s);
}

pub(super) fn no_esta(s: &mut State) {
    buscada(s, "nosferatu de 1931", "Nosferatu", nosferatus(), None);
    ya_buscado(s);
}

/// Se pidió descargar una que no ha salido: las que se parecen van aparte, y se sigue hablando de la que falta.
pub(super) fn se_parecen(s: &mut State) {
    let filas = vec![
        peli("El faro de uno y otro (1931) 1080p", 3, 41),
        peli("Faro del fin del mundo (1971) 720p", 1, 12),
    ];
    buscada(
        s,
        "busca faro uno y descárgamela",
        "Faro Uno",
        filas.clone(),
        None,
    );
    // Ya está decidida: si no, la app la decide por su cuenta a los pocos segundos y la escena cambia sola.
    ya_buscado(s);
    if let Some(b) = &mut s.busqueda {
        b.dictamen = Some(crate::dictamen::Dictamen::NoEsta { casi: None });
    }
    let Some(i) = s.mensajes.iter().rposition(|m| m.busqueda.is_some()) else {
        return;
    };
    if let Some(m) = s.mensajes.get_mut(i) {
        m.texto = tf!("No he encontrado «{}».", "Faro Uno");
        (m.veredicto, m.parecidas, m.resultados) = (None, true, filas);
        m.consulta = Some("Faro Uno".to_owned());
    }
    s.mensajes.push(Mensaje::nuevo(
        Rol::Usuario,
        "donde la has metido y cuanto le queda",
    ));
    s.mensajes.push(Mensaje::nuevo(
        Rol::Asistente,
        tf!(
            "{nombre} no está en Descargas: no la he encontrado.",
            nombre = "«Faro Uno»"
        ),
    ));
}

pub(super) fn duda(s: &mut State) {
    let nombre = "El fantasma de la ópera";
    let lectura = |tipo, dato: &str| Lectura {
        id: "Q1".to_owned(),
        tipo,
        nombre: nombre.to_owned(),
        dato: dato.to_owned(),
        tambien: None,
    };
    let ficha = Ficha {
        nombre: nombre.to_owned(),
        lecturas: vec![
            lectura(Tipo::Libro, "novela de Gaston Leroux"),
            lectura(Tipo::Pelicula, "película de 1925"),
        ],
        ..Ficha::default()
    };
    let libro = "El fantasma de la ópera - Gaston Leroux";
    let filas = vec![
        peli("El fantasma de la ópera (1925)", 2, 30),
        resultado(libro, SourceKind::Gutenberg, Category::Libros, 0, 3),
    ];
    buscada(s, nombre, nombre, filas, Some(ficha));
    ya_buscado(s);
}

pub(super) fn a_fondo(s: &mut State) {
    buscada(s, "nosferatu de 1931", "Nosferatu", nosferatus(), None);
    if let Some(b) = &mut s.busqueda {
        b.rondas = Rondas::de_muestra(
            Marcha::EnMarcha,
            5,
            12,
            "Nosferatu – Eine Symphonie des Grauens",
        );
    }
    s.reordenar();
}

/// En Buscar, sin nada todavía.
pub(super) fn buscar_a_fondo(s: &mut State) {
    let nombre = "La isla del tesoro ilustrada";
    buscada(s, nombre, nombre, Vec::new(), None);
    s.pantalla = Pantalla::Buscar;
    s.consulta = rune::TextEdit::new(nombre);
    if let Some(b) = &mut s.busqueda {
        b.pedido = None;
        b.rondas = Rondas::de_muestra(Marcha::EnMarcha, 2, 14, "Treasure Island");
    }
    s.reordenar();
}

/// Y cuando ya han contestado todas: se ofrece seguir.
pub(super) fn buscar_nada(s: &mut State) {
    buscar_a_fondo(s);
    if let Some(b) = &mut s.busqueda {
        b.rondas = Rondas::default();
    }
}
