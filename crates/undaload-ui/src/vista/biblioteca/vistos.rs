//! Lo que se ha visto, por fechas.

use crate::idioma::text;
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant};

use crate::consultor::ahora;
use crate::formato;
use crate::icons;
use crate::state::State;
use crate::vista::Lienzo;
use crate::vista::dialogos::Partes;
use crate::vista::piezas::Dice as _;
use crate::vistos;

/// Alto de cada renglón, sea un día o algo visto.
const RENGLON: f32 = 34.0;

/// Lo que va en cada renglón.
enum Renglon<'a> {
    Dia(String),
    Visto {
        clave: &'a str,
        titulo: &'a str,
        hora: String,
    },
}

/// «Hoy», «Ayer» o la fecha.
fn cuando(dia: &str, hoy: &str, ayer: &str, unix: i64) -> String {
    if dia == hoy {
        t!("Hoy").to_owned()
    } else if dia == ayer {
        t!("Ayer").to_owned()
    } else {
        formato::fecha(unix)
    }
}

fn renglones(s: &State, ahora: i64) -> Vec<Renglon<'_>> {
    let (hoy, _) = formato::dia_y_hora(ahora);
    let (ayer, _) = formato::dia_y_hora(ahora - 86_400);
    let mut lista = Vec::new();
    let mut ultimo = String::new();
    for (clave, v) in s.vistos.por_fecha(crate::adultos::con_lo_demas(s)) {
        let (dia, hora) = formato::dia_y_hora(v.cuando);
        if dia != ultimo {
            lista.push(Renglon::Dia(cuando(&dia, &hoy, &ayer, v.cuando)));
            ultimo = dia;
        }
        lista.push(Renglon::Visto {
            clave,
            titulo: &v.titulo,
            hora,
        });
    }
    lista
}

pub(super) fn partes(s: &State, l: &Lienzo) -> Partes {
    let ahora = ahora();
    let cuantos = renglones(s, ahora).len();
    let alto = l.k.text_size(RENGLON);
    let cuerpo = if cuantos == 0 {
        text(t!("Aquí saldrá lo que acabes de ver."))
            .font(l.k.ty.ui)
            .color(l.tk.tinta[1])
    } else {
        let lienzo = l.clone();
        col()
            .key("vistos")
            .role("list")
            .label(t!("Lo que has visto"))
            .w_full()
            .h((cuantos as f32 * alto).min((l.alto - 260.0).clamp(160.0, 440.0)))
            .scroll(ScrollSpec::default())
            .mask_fade_y(0.0, 0.03)
            .child(col().w_full().growth(GrowthSpec::default()).virtual_rows(
                cuantos,
                alto,
                move |s: &State, i| match renglones(s, ahora).get(i) {
                    Some(Renglon::Visto { clave, .. }) => format!("visto-{clave}").into(),
                    _ => format!("dia-{i}").into(),
                },
                move |s: &State, i| match renglones(s, ahora).get(i) {
                    Some(r) => renglon(&lienzo, r, alto),
                    None => el(),
                },
            ))
    };
    let pie = row()
        .w_full()
        .gap(8.0)
        .children((cuantos > 0).then(|| {
            Button::new(t!("Vaciar la lista"))
                .variant(ButtonVariant::Ghost)
                .on_press(vistos::vaciar_la_lista)
                .build(&l.k)
                .key("vaciar-vistos")
        }))
        .child(el().grow(1.0))
        .child(
            Button::new(t!("Cerrar"))
                .on_press(|s: &mut State| s.dialogo = None)
                .build(&l.k)
                .key("cancelar"),
        );
    (
        t!("Vistos"),
        t!(
            "Lo que has terminado de ver, lo último primero. Quitar algo de aquí no lo deja sin ver."
        ),
        cuerpo,
        pie,
    )
}

fn renglon(l: &Lienzo, r: &Renglon<'_>, alto: f32) -> El {
    match r {
        Renglon::Dia(dia) => row().w_full().h(alto).px(8.0).items_end().pb(4.0).child(
            text(dia.clone())
                .role("heading")
                .font(l.k.ty.text_small_medium)
                .color(l.tk.tinta[1]),
        ),
        Renglon::Visto {
            clave,
            titulo,
            hora,
        } => {
            let (al_abrir, al_quitar) = ((*clave).to_owned(), (*clave).to_owned());
            row()
                .role("listitem")
                .label(crate::idioma::dicho((*titulo).to_owned()))
                .w_full()
                .h(alto)
                .px(8.0)
                .gap(10.0)
                .items_center()
                .radius(l.tk.r_ctl)
                .hover_fill(l.tk.fill[0])
                .child(
                    row()
                        .key("abrir-visto")
                        .role("button")
                        .label(crate::idioma::dicho(tf!(
                            "Ver otra vez {titulo}, visto a las {hora}"
                        )))
                        .focusable(true)
                        .focus_ring(2.0, 2.0, l.tk.accent)
                        .radius(l.tk.r_chip)
                        .h_full()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(10.0)
                        .items_center()
                        .on_press(move |s: &mut State, _: &mut Tx| {
                            s.dialogo = None;
                            vistos::abrir(s, &al_abrir);
                        })
                        .child(
                            text((*titulo).to_owned())
                                .font(l.k.ty.ui)
                                .color(l.tk.tinta[0])
                                .truncate()
                                .grow(1.0)
                                .min_w(0.0),
                        )
                        .child(
                            text(hora.clone())
                                .font(l.k.ty.text_small)
                                .font_features([(*b"tnum", 1)])
                                .color(l.tk.tinta[2]),
                        ),
                )
                .child(
                    IconButton::new(&icons::QUITAR)
                        .variant(IconButtonVariant::GhostMuted)
                        .dice_corto(t!("Quitar de la lista"), tf!("Quitar {titulo} de la lista"))
                        .on_press(move |s: &mut State| vistos::quitar_de_la_lista(s, &al_quitar))
                        .build(&l.k)
                        .key("quitar-visto"),
                )
        }
    }
}
