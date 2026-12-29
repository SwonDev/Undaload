//! Los temas y las extensiones de la persona, con los de muestra.

use std::sync::Arc;

use serde_json::{Value, json};
use undaload_extensiones::trato::Entrada;

use crate::mis_extensiones::{cuadro_de_muestra, poner_de_muestra};
use crate::state::{Pantalla, State};
use crate::temas::suyo::TemaSuyo;

const POR_DIA: &str = include_str!("muestras/extensiones/compartido-por-dia.extension");
const SIN_SITIO: &str = include_str!("muestras/extensiones/sin-sitio-se-para.extension");
const GENTE: &str = include_str!("muestras/extensiones/gente.extension");

/// Los de muestra: de lo más quieto a lo más vivo.
const TEMAS: [&str; 6] = [
    include_str!("muestras/temas/gaceta.tema"),
    include_str!("muestras/temas/umbria.tema"),
    include_str!("muestras/temas/escarcha.tema"),
    include_str!("muestras/temas/albero.tema"),
    include_str!("muestras/temas/almagre.tema"),
    include_str!("muestras/temas/verbena.tema"),
];

/// Ajustes, con seis temas suyos detrás de los de serie.
pub(super) fn temas(s: &mut State) {
    s.pantalla = Pantalla::Ajustes;
    let suyos = TEMAS.iter().enumerate();
    let suyos = suyos.map(|(i, t)| TemaSuyo::leer(&format!("muestra-{i}"), t).expect("vale"));
    s.mis_temas.todos = suyos.map(Arc::new).collect();
}

/// Lo que contesta la de «Compartido por día», sin su programa.
fn por_dia(e: &Entrada) -> Value {
    const DIAS: [&str; 7] = ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"];
    let dias = e.compartido.as_deref().unwrap_or_default();
    let dias = &dias[dias.len().saturating_sub(7)..];
    let suma: u64 = dias.iter().map(|d| d.subido).sum();
    let barras = dias.iter().zip(DIAS);
    let barras = barras.map(|(d, nombre)| json!({"nombre": nombre, "valor": d.subido}));
    json!({"piezas": [
        {"tipo": "cifra", "titulo": "Compartido estos siete días", "valor": suma, "formato": "bytes"},
        {"tipo": "barras", "titulo": "Por día", "formato": "bytes", "datos": barras.collect::<Vec<_>>()},
    ]})
}

fn sin_sitio(e: &Entrada) -> Value {
    let bajan = e
        .descargas
        .iter()
        .flatten()
        .filter(|d| d.estado == "bajando");
    let mut ordenes: Vec<Value> = bajan
        .map(|d| json!({"que": "pausar", "fila": d.id}))
        .collect();
    ordenes.push(json!({"que": "avisar", "valor": "Quedan 41 GB libres. He parado 2 descargas."}));
    json!({"ordenes": ordenes})
}

fn gente(e: &Entrada) -> Value {
    let n = e.fila.as_ref().and_then(|f| f.pares);
    json!({"columna": {"valor": n.map_or_else(|| json!(""), |n| json!(n)), "formato": "numero"}})
}

/// Descargas con un medidor y una columna de la persona.
pub(super) fn en_descargas(s: &mut State) {
    super::descargas(s);
    poner_de_muestra(s, POR_DIA, por_dia);
    poner_de_muestra(s, GENTE, gente);
}

/// Lo que se lee antes de ponerla. Solo mira: no avisa de nada.
pub(super) fn nueva(s: &mut State) {
    super::descargas(s);
    cuadro_de_muestra(s, POR_DIA, por_dia, false);
}

/// La que actúa: lo que puede hacer va delante y más fuerte.
pub(super) fn regla(s: &mut State) {
    super::descargas(s);
    cuadro_de_muestra(s, SIN_SITIO, sin_sitio, false);
}

pub(super) fn codigo(s: &mut State) {
    super::descargas(s);
    cuadro_de_muestra(s, GENTE, gente, true);
}

/// La prueba falla: se dice en qué, y no se puede poner.
pub(super) fn falla(s: &mut State) {
    super::descargas(s);
    cuadro_de_muestra(s, POR_DIA, |_| json!({"piezas": [{"tipo": "tarta"}]}), true);
}

/// La hoja de un panel.
pub(super) fn panel(s: &mut State) {
    super::descargas(s);
    let archivo = POR_DIA.replace("clase: medidor", "clase: panel");
    poner_de_muestra(s, &archivo, por_dia);
    let id = s.mis_extensiones.todas[0].id.clone();
    crate::mis_extensiones::abrir_panel(s, &id);
}

/// En Ajustes: una que mira, una que actúa y una que se apagó sola.
pub(super) fn en_ajustes(s: &mut State) {
    s.pantalla = Pantalla::Ajustes;
    poner_de_muestra(s, POR_DIA, por_dia);
    poner_de_muestra(s, SIN_SITIO, sin_sitio);
    poner_de_muestra(s, GENTE, gente);
    if let Some(p) = s.mis_extensiones.todas.last_mut() {
        p.encendida = false;
        p.motivo = Some("tarda demasiado: no acaba nunca o da demasiadas vueltas".to_owned());
    }
    // Van al final del apartado.
    s.donde
        .ensenar("lista-de-ajustes".to_owned(), "bloque-Tus extensiones");
}
