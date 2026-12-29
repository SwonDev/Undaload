//! Lo que Undine hace sola cada cierto tiempo: su fila en Ajustes, con todo lo encargado y cómo quitarlo.

use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant};

use super::Lienzo;
use super::ajustes::{Ajuste, Mando, fila};
use super::piezas::dato;
use crate::citas::{self, Cita};
use crate::idioma::text;
use crate::state::State;

pub(super) fn en_ajustes(s: &State, l: &Lienzo) -> Ajuste {
    let suyas = &s.preferencias.citas;
    let cuantas = match suyas.len() {
        0 => t!("Ninguno").to_owned(),
        n => n.to_string(),
    };
    fila(
        l,
        t!("Encargos que se repiten"),
        t!("Pídeselos a Undine: «cada viernes, ordena Descargas». Los hace con la app abierta"),
        Mando::pequeno(dato(l, cuantas)),
    )
    .debajo((!suyas.is_empty()).then(|| todos(l, suyas)))
    .tambien(t!(
        "undine asistente cada dia semana mes programar automatico"
    ))
}

fn todos(l: &Lienzo, suyas: &[Cita]) -> El {
    col()
        .key("encargos-que-se-repiten")
        .role("list")
        .label(t!("Encargos que se repiten"))
        .w_full()
        .pb(12.0)
        .children(suyas.iter().map(|c| uno(l, c)))
}

fn uno(l: &Lienzo, c: &Cita) -> El {
    let id = c.id;
    row()
        .key(format!("encargo-{id}"))
        .role("listitem")
        .w_full()
        .py(6.0)
        .gap(8.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(c.que.clone())
                        .font(l.k.ty.body)
                        .color(l.tk.tinta[0])
                        .wrap_anywhere(),
                )
                .child(dato(l, c.cuando())),
        )
        .child(
            Button::new(t!("Quitar"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| {
                    citas::quitar(s, id);
                })
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Quitar «{}»", c.que)))
                .key("quitar"),
        )
}
