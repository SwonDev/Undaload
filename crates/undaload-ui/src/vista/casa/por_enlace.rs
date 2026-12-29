//! Lo que se ve de los enlaces para quien no tiene Undaload: el cuadro que los hace y cómo va cada uno.

use crate::idioma::text;
use rune::{El, Tx, col, icon, row};
use rune_kit::{Button, ButtonVariant};

use super::super::Lienzo;
use super::super::bloques::bloque;
use super::super::dialogos::{Partes, cerrar_y_ya, con_salida};
use super::super::marea::olita;
use super::super::piezas::{dato, estado, principal};
use super::iguales::renglon;
use crate::formato;
use crate::icons;
use crate::por_enlace::{self, Dado, Fase};
use crate::state::State;

/// Los que se han dado. Nada mientras no haya ninguno.
pub(super) fn dados(s: &State, l: &Lienzo) -> Option<El> {
    let todos = &s.casa.enlaces.dados;
    (!todos.is_empty()).then(|| {
        bloque(
            l,
            t!("Enlaces para quien no tiene Undaload"),
            todos.iter().map(|d| fila(l, d)),
        )
        .key("enlaces-dados")
    })
}

fn fila(l: &Lienzo, d: &Dado) -> El {
    let (dicho, mal) = por_enlace::como_va(&d.marcha);
    let tinta = if mal { l.tk.warn } else { l.tk.tinta[2] };
    let id = d.id;
    let acabado = d.marcha.acabada();
    let copiar = (!acabado).then(|| {
        Button::new(t!("Copiar"))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State, tx: &mut Tx| por_enlace::copiar(s, id, tx))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "Copiar el enlace de {}",
                d.titulo
            )))
            .key(format!("copiar-dado-{id}"))
    });
    let quitar = Button::new(t!("Quitar"))
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut State| por_enlace::quitar(s, id))
        .build(&l.k)
        .help(if acabado {
            t!("Lo quita de esta lista")
        } else {
            t!("Deja de valer, también si lo están descargando")
        })
        .label(crate::idioma::dicho(tf!(
            "Quitar el enlace de {}",
            d.titulo
        )))
        .key(format!("quitar-dado-{id}"));
    let dichos = col()
        .child(
            text(d.titulo.clone())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .truncate()
                .help_when_truncated(d.titulo.clone()),
        )
        .child(
            text(dicho)
                .font(l.k.ty.text_small)
                .color(tinta)
                .wrap()
                .max_lines(0)
                .role("status"),
        );
    let mandos = row().gap(4.0).children(copiar).child(quitar);
    renglon(l, &icons::ENLACE, dichos, Some(mandos), None)
        // El bloque ya le da su aire a los lados.
        .px(0.0)
        .key(format!("dado-{id}"))
}

/// El cuadro: qué es, quién ve qué, y un solo botón que lo hace y lo copia.
pub(super) fn cuadro(l: &Lienzo, (titulo, bytes): (&str, Option<u64>), fase: &Fase) -> Partes {
    let mut cuerpo = col()
        .w_full()
        .gap(14.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(icon(&icons::DOCUMENTO, 18.0).color(l.tk.tinta[1]))
                .child(
                    text(titulo.to_owned())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .children(bytes.map(|n| dato(l, formato::tamano(n)))),
        )
        .child(
            text(t!(
                "Vale un día y para una persona, mientras Undaload esté abierta en este Mac."
            ))
            .font(l.k.ty.ui)
            .color(l.tk.tinta[1])
            .wrap(),
        )
        .child(
            dato(
                l,
                t!(
                    "Para poner en contacto a este Mac con el otro navegador, GitHub, Nostr y Cloudflare ven sus direcciones de Internet y cuándo entran. Nunca qué mandas."
                ),
            )
            .key("quien-ve-que")
            .max_lines(0),
        );
    let hacer = |nombre: &'static str| {
        Button::new(crate::idioma::dicho(nombre))
            .skin(principal(&l.k, &l.tk))
            .aria_disabled(matches!(fase, Fase::Haciendo(_)))
            .on_press(|s: &mut State| por_enlace::hacer(s))
            .build(&l.k)
            .key("hacer-enlace")
    };
    let pie = match fase {
        Fase::Antes => con_salida(l, t!("Cancelar"), hacer(t!("Copiar enlace"))),
        Fase::Haciendo(_) => {
            cuerpo = cuerpo.child(
                row()
                    .gap(10.0)
                    .items_center()
                    .role("status")
                    .child(olita(l))
                    .child(dato(l, t!("Preparando el enlace…"))),
            );
            con_salida(l, t!("Cancelar"), hacer(t!("Copiar enlace")))
        }
        Fase::Mal(motivo) => {
            let dicho = formato::mayuscula(motivo);
            cuerpo = cuerpo.child(estado(l, &icons::ALERTA, dicho, l.tk.bad));
            con_salida(l, t!("Cancelar"), hacer(t!("Reintentar")))
        }
        Fase::Copiado => {
            let dicho = t!("Copiado. Pégalo en un mensaje o en un correo");
            cuerpo = cuerpo.child(estado(l, &icons::HECHO, dicho, l.tk.ok));
            cerrar_y_ya(l)
        }
    };
    (
        t!("Un enlace, para quien no tiene Undaload"),
        t!("Lo abre en su navegador y lo guarda. Va cifrado y directo desde este Mac."),
        cuerpo,
        pie,
    )
}
