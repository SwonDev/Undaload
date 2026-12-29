//! Debajo de lo que contesta, plegado: las páginas y las fichas de las que sale.

use rune::{El, col, icon, row, text};

use super::Lienzo;
use crate::icons;
use crate::state::{Mensaje, State};

/// «Wikipedia», «tvmaze.com»: de quién es la página.
fn sitio(url: &str) -> &str {
    let sin = url.split_once("://").map_or(url, |(_, resto)| resto);
    let casa = sin.split('/').next().unwrap_or(sin);
    if casa.ends_with("wikipedia.org") {
        return "Wikipedia";
    }
    casa.strip_prefix("www.").unwrap_or(casa)
}

pub(super) fn plegado(l: &Lienzo, i: usize, m: &Mensaje) -> Option<El> {
    if m.consultado.is_empty() {
        return None;
    }
    let abierto = m.consultado_a_la_vista;
    let dice = match m.consultado.len() {
        1 => t!("Sale de una página").to_owned(),
        n => tf!("Sale de {n} páginas"),
    };
    let titulo = row()
        .key(format!("de-donde-sale-{i}"))
        .role("button")
        .label(dice.clone())
        .expanded(abierto)
        .min_h(28.0)
        .gap(6.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[1])
        .on_press(move |s: &mut State| {
            if let Some(m) = s.mensajes.get_mut(i) {
                m.consultado_a_la_vista = !m.consultado_a_la_vista;
            }
        })
        .child(
            icon(&icons::DESPLEGAR, 14.0)
                .color(l.tk.tinta[1])
                .rotate(if abierto {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                }),
        )
        .child(text(dice).font(l.k.ty.text_small).color(l.tk.tinta[1]));
    let suyas = m.consultado.iter().enumerate().filter(|_| abierto);
    let suyas = suyas.map(|(n, (nombre, url))| {
        row()
            .key(format!("de-donde-sale-{i}-{n}"))
            .role("link")
            .label(tf!("{nombre}, en {}", sitio(url)))
            .min_h(28.0)
            .pl(20.0)
            .gap(6.0)
            .items_center()
            .radius(l.tk.r_ctl)
            .hover_fill(l.tk.fill[1])
            .on_press(super::buscar::abrir_web(url.clone()))
            .child(
                text(format!("{nombre} · {}", sitio(url)))
                    .font(l.k.ty.text_small)
                    .color(l.tk.accent)
                    .wrap()
                    .min_w(0.0),
            )
    });
    Some(col().items_start().child(titulo).children(suyas))
}

#[cfg(test)]
mod pruebas {
    use super::sitio;

    #[test]
    fn se_dice_de_quien_es_la_pagina() {
        assert_eq!(sitio("https://es.wikipedia.org/wiki/Airbag"), "Wikipedia");
        assert_eq!(sitio("https://www.tvmaze.com/shows/82/x"), "tvmaze.com");
        assert_eq!(sitio("nada"), "nada");
    }
}
