//! «Acerca de»: la ola, el nombre y la versión.

use crate::idioma::text;
use rune::{TextStyle, Tx, col};
use rune_kit::{Button, ButtonVariant};

use super::Lienzo;
use super::dialogos::{Partes, abrir_licencias};
use super::ola::{Lugar, ola_viva};
use super::piezas::principal;
use crate::al_dia::version_entera;
use crate::state::{Dialogo, State};

pub(super) fn cuadro(s: &State, l: &Lienzo) -> Partes {
    let cuerpo = col()
        .key("acerca")
        .w_full()
        .items_center()
        .gap(4.0)
        .child(ola_viva(s, l, Lugar::Dialogo, 270.0))
        .child(
            text(t!("Undaload"))
                .font(TextStyle::new(28.0, 700.0))
                .color(l.tk.tinta[0])
                .mt(6.0),
        )
        .child(
            text(tf!("Versión {VERSION}", VERSION = version_entera()))
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1]),
        );
    let pie = super::dialogos::pie(
        l,
        vec![
            Button::new(t!("Licencias"))
                .variant(ButtonVariant::Ghost)
                .on_press(abrir_licencias)
                .build(&l.k)
                .label(t!("Ver las licencias"))
                .key("acerca-licencias"),
        ],
        Button::new(t!("Qué hay de nuevo"))
            .skin(principal(&l.k, &l.tk))
            .on_press(|s: &mut State, _: &mut Tx| s.abrir(Dialogo::Estreno))
            .build(&l.k)
            .key("acerca-novedades"),
    );
    (t!("Acerca de Undaload"), "", cuerpo, pie)
}
