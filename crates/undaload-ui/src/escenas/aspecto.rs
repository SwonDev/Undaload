//! Las pantallas con la letra y la densidad en sus extremos.

use super::{ajustes, descargas, detalle, fuentes, resultados};
use crate::apariencia::{Densidad, Letra};
use crate::state::State;

fn con(s: &mut State, escena: fn(&mut State), densidad: Densidad, letra: Letra) {
    escena(s);
    s.apariencia.densidad = densidad;
    s.apariencia.letra = letra;
}

pub(super) fn letra_ajustes(s: &mut State) {
    con(s, ajustes, Densidad::Normal, Letra::MuyGrande);
}

pub(super) fn letra_fuentes(s: &mut State) {
    con(s, fuentes, Densidad::Normal, Letra::MuyGrande);
}

pub(super) fn letra_asistente_fuentes(s: &mut State) {
    con(
        s,
        super::fuentes_nuevas::propuestas,
        Densidad::Normal,
        Letra::MuyGrande,
    );
}

pub(super) fn letra_ficha(s: &mut State) {
    con(s, detalle, Densidad::Comoda, Letra::MuyGrande);
}

pub(super) fn letra_descargas(s: &mut State) {
    con(s, descargas, Densidad::Comoda, Letra::MuyGrande);
}

pub(super) fn compacta_resultados(s: &mut State) {
    con(s, resultados, Densidad::Compacta, Letra::Menor);
}

pub(super) fn compacta_descargas(s: &mut State) {
    con(s, descargas, Densidad::Compacta, Letra::Menor);
}

/// Se busca un ajuste por lo que dice, no por su nombre.
pub(super) fn ajustes_buscar(s: &mut State) {
    ajustes(s);
    s.selectores.filtro = rune::TextEdit::new("vpn");
}

/// Lo que se pregunta de la Biblioteca, y lo que no.
pub(super) fn ajustes_fichas(s: &mut State) {
    ajustes(s);
    s.selectores.filtro = rune::TextEdit::new("fichas");
    s.selectores
        .explicados
        .insert("Fichas de tu Biblioteca".to_owned());
}

/// El navegador de Undaload y dónde se abren las páginas.
pub(super) fn ajustes_paginas(s: &mut State) {
    ajustes(s);
    s.selectores.filtro = rune::TextEdit::new("páginas web");
}

pub(super) fn ajustes_buscar_nada(s: &mut State) {
    ajustes(s);
    s.selectores.filtro = rune::TextEdit::new("cafetera");
}

/// Con una VPN elegida, Privacidad cuenta qué va por ella.
pub(super) fn ajustes_por_la_vpn(s: &mut State) {
    ajustes(s);
    crate::la_vpn::con_una_de_muestra(s, true);
    s.selectores
        .explicados
        .insert("Todo va por tu VPN".to_owned());
    s.selectores.pedido = Some(crate::vista::ajustes::Apartado::Privacidad);
}

/// Con las explicaciones enteras a la vista y lo técnico desplegado.
pub(super) fn ajustes_explicado(s: &mut State) {
    ajustes(s);
    s.selectores.avanzado = Some(true);
    for nombre in [
        "Horario de descarga lenta",
        "Búsqueda privada",
        "Descargar solo por",
    ] {
        s.selectores.explicados.insert(nombre.to_owned());
    }
}
