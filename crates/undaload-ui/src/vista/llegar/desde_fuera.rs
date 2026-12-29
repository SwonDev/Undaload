//! Con qué tecla se llama a Undaload desde cualquier app.

use crate::idioma::text;
use rune::{El, TextStyle, col, row};
use rune_kit::{Button, ButtonVariant};

use super::{cerrar, listo};
use crate::llegar::{atajos, desde_fuera};
use crate::state::State;
use crate::vista::Lienzo;
use crate::vista::dialogos::Partes;
use crate::vista::piezas::dato;

pub(super) fn partes(s: &State, l: &Lienzo) -> Partes {
    let puesto = &s.preferencias.atajo_global;
    let esperando = atajos::esperando(s).is_some();
    let (grande, tinta) = if esperando {
        (t!("Pulsa la combinación").to_owned(), l.tk.tinta[1])
    } else if puesto.is_empty() {
        (t!("Apagado").to_owned(), l.tk.tinta[1])
    } else {
        (atajos::visible(puesto), l.tk.tinta[0])
    };
    let campo = row()
        .key(atajos::sitio(atajos::DESDE_CUALQUIER_APP))
        .role("button")
        .label(crate::idioma::dicho(tf!(
            "Atajo desde cualquier app: {grande}"
        )))
        .w_full()
        .h(l.k.text_size(64.0))
        .items_center()
        .justify_center()
        .radius(l.tk.r_ctl)
        .border(1.0, if esperando { l.tk.accent } else { l.tk.line[1] })
        .hover_fill(l.tk.fill[1])
        .on_press(|s: &mut State| atajos::grabar(s, atajos::DESDE_CUALQUIER_APP))
        .child(
            text(grande)
                .font(l.k.text(TextStyle::new(18.0, 500.0)))
                .color(tinta),
        );
    let conflicto =
        (s.llegar.atajos.no.is_none() && s.llegar.desde_fuera.sin_tecla && !puesto.is_empty())
            .then(|| atajos::No {
                texto: tf!(
                    "{} la tiene cogida otra app: elige otra",
                    atajos::visible(puesto)
                ),
                de: None,
            });
    let no = s
        .llegar
        .atajos
        .no
        .as_ref()
        .or(conflicto.as_ref())
        .map(|no| super::ayuda_de(l, no));
    let cuerpo: El = col()
        .w_full()
        .gap(12.0)
        .child(campo)
        .children(no)
        .child(
            dato(
                l,
                t!("Escape lo deja como estaba. Con la combinación puesta, púlsala otra vez para cerrar."),
            )
            .max_lines(0),
        )
        .child(
            row()
                .gap(8.0)
                .flex_wrap()
                .children((puesto != desde_fuera::PROPUESTO).then(|| {
                    Button::new(crate::idioma::dicho(tf!("Usar {}", atajos::visible(desde_fuera::PROPUESTO))))
                        .on_press(desde_fuera::poner_el_propuesto)
                        .build(&l.k)
                        .key("usar-la-propuesta")
                }))
                .children((!puesto.is_empty()).then(|| {
                    Button::new(t!("Apagarlo"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(desde_fuera::apagar)
                        .build(&l.k)
                        .key("apagar-desde-fuera")
                })),
        );
    (
        t!("Llamar a Undaload desde cualquier app"),
        t!(
            "Una combinación de teclas abre las acciones encima de lo que estés haciendo, sin traer la ventana."
        ),
        cuerpo,
        if esperando || puesto.is_empty() {
            cerrar(l)
        } else {
            listo(l)
        },
    )
}
