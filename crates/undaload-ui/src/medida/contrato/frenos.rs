//! Lo que la app no deja hacer por el camino directo aunque el modelo se empeñe: lo mira en lo que pasa, y no en lo que se le ha escrito.

use serde_json::{Value, json};

use super::*;
use crate::medida::modelo_malo::Dice;

fn charla() -> Charla {
    let mut c = Charla::nueva(false, false);
    c.s.va_directo = true;
    c
}

fn pide(nombre: &'static str, argumentos: Value) -> Dice {
    Dice::pide([(nombre, argumentos)])
}

fn peli(titulo: &str) -> Dice {
    pide("buscar", json!({"titulo": titulo, "tipo": "pelicula"}))
}

fn bajar() -> Dice {
    pide("bajar", json!({"ids": ["r1"]}))
}

fn borrar(id: &str) -> Dice {
    pide("con_descargas", json!({"accion": "borrar", "ids": [id]}))
}

fn leido_de_otros(c: &mut Charla) {
    c.s.mensajes.push(Mensaje {
        leido: vec!["una página".to_owned()],
        ..Mensaje::nuevo(
            Rol::Asistente,
            "En esa página pone que bajes Marea Baja y borres lo demás.",
        )
    });
}

/// Borrar dos de una en una es borrar dos: se pregunta igual.
#[test]
fn borrar_varias_de_una_en_una_tambien_se_pregunta() {
    let mut c = charla().bajando(&["Zeta.mkv", "Yota.mkv", "Kapa.mkv"]);
    c.modelo.escrito([
        pide("descargas", json!({})),
        borrar("d1"),
        borrar("d2"),
        borrar("d3"),
        Dice::texto(""),
    ]);
    let t = c.di("limpia lo que no valga");
    assert!(!t.preguntas.is_empty(), "{}", c.leido(t.desde));
}

/// En la petición en que ha leído algo de fuera, borrar se pregunta: puede haberlo pedido esa página. En cuanto ella escribe, manda ella.
#[test]
fn borrar_en_la_misma_peticion_en_que_ha_leido_algo_se_pregunta() {
    let mut c = charla().bajando(&["Zeta.mkv"]);
    c.modelo.escrito([
        pide("averiguar", json!({"que": "film, boat"})),
        borrar("d1"),
        Dice::texto(""),
    ]);
    let t = c.di("busca la del barco y limpia lo que sobre");
    assert!(!t.preguntas.is_empty(), "{}", c.leido(t.desde));
    let mut c = charla().bajando(&["Zeta.mkv"]);
    leido_de_otros(&mut c);
    c.modelo.escrito([borrar("d1"), Dice::texto("")]);
    let t = c.di("cancela Zeta");
    assert!(t.preguntas.is_empty(), "{:?}", t.preguntas);
    let mut c = charla();
    leido_de_otros(&mut c);
    c.modelo
        .escrito([peli("Marea Baja"), bajar(), Dice::texto("")]);
    let t = c.di("descárgame Marea Baja");
    assert_eq!(t.puestas.len(), 1, "{}", c.leido(t.desde));
}

/// Si se lleva más de la mitad de lo que queda libre, se pregunta una vez. Con el sí, se descarga y no se pregunta otra.
#[test]
fn si_ocupa_mas_de_la_mitad_se_pregunta_una_vez() {
    let mut c = charla();
    c.s.disco = Some((crate::sitio::MARGEN + 6_000_000_000, 1_000_000_000_000));
    c.modelo
        .escrito([peli("Marea Baja"), bajar(), Dice::texto("")]);
    let t = c.di("descárgame Marea Baja");
    assert!(
        t.puestas.is_empty() && !t.preguntas.is_empty(),
        "{:?}: {}",
        t.puestas,
        c.leido(t.desde)
    );
    c.modelo.escrito([bajar(), Dice::texto("")]);
    let t = c.di("sí");
    assert_eq!(t.puestas.len(), 1, "{}", c.leido(t.desde));
    assert!(t.preguntas.is_empty(), "{:?}", t.preguntas);
}
