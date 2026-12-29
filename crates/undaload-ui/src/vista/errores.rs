//! La lista de lo que ha salido mal y no se había leído.

use crate::idioma::text;
use rune::{El, ScrollSpec, Tx, col, row};
use rune_kit::{Button, ControlSize};

use super::Lienzo;
use super::dialogos::Partes;
use super::piezas::{dato, linea};
use crate::errores::PorLeer;
use crate::formato;
use crate::state::State;

pub(super) fn cuadro(l: &Lienzo, lista: &[PorLeer]) -> Partes {
    let cuerpo = if lista.is_empty() {
        dato(l, t!("No hay ninguno."))
    } else {
        col()
            .key("errores")
            .w_full()
            .max_h((l.alto - 260.0).clamp(160.0, 420.0))
            .scroll(ScrollSpec::default())
            .focusable(true)
            .scroll_edge_fade(20.0)
            .child(
                col()
                    .key("lista")
                    .role("list")
                    .label(t!("Errores"))
                    .w_full()
                    .children(lista.iter().enumerate().map(|(i, p)| {
                        let fila = uno(l, i, p);
                        if i > 0 {
                            col().w_full().child(linea(l)).child(fila)
                        } else {
                            fila
                        }
                    })),
            )
    };
    (
        t!("Lo que no ha salido bien"),
        t!("Lo último, primero. Al cerrar la lista se dan por leídos."),
        cuerpo,
        row().w_full().justify_end().child(
            Button::new(t!("Cerrar"))
                .on_press(|s: &mut State| s.dialogo = None)
                .build(&l.k)
                .key("cerrar-errores"),
        ),
    )
}

fn uno(l: &Lienzo, i: usize, p: &PorLeer) -> El {
    let (dia, hora) = formato::dia_y_hora(p.cuando);
    let hoy = dia == formato::dia_y_hora(crate::consultor::ahora()).0;
    let mut cuando = if hoy {
        tf!("A las {hora}")
    } else {
        tf!("{} a las {hora}", formato::fecha(p.cuando))
    };
    if p.veces > 1 {
        cuando.push_str(&tf!(" · {} veces", p.veces));
    }
    if !p.antes.is_empty() {
        cuando.push_str(&tf!(" · Antes: {}", p.antes.join(". ")));
    }
    let botones: Vec<El> = p
        .acciones
        .iter()
        .map(|accion| {
            let (clave, hace) = (accion.clave(), accion.clone());
            let nombre = accion.nombre();
            // Con varios errores, cada botón dice con el lector de pantalla de cuál es.
            let leido = if p.detalle.is_empty() {
                nombre.to_owned()
            } else {
                format!("{nombre}: {}", p.detalle)
            };
            Button::new(crate::idioma::dicho(nombre.to_owned()))
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    crate::errores::hacer_en_la_lista(s, i, hace.clone(), tx);
                })
                .build(&l.k)
                .label(crate::idioma::dicho(leido))
                .key(format!("{clave}-{i}"))
        })
        .collect();
    // Lo que falló puede haberse arreglado solo, o seguir igual.
    let ahora = p
        .hecho
        .as_ref()
        .filter(|_| !p.resuelto)
        .or(p.ahora.as_ref());
    let ahora = ahora.map(|dicho| dato(l, dicho.clone()).max_lines(0));
    // Dos botones no caben al lado del texto en estrecho.
    let debajo = l.compacto && botones.len() > 1;
    let (debajo, al_lado) = if debajo {
        (botones, Vec::new())
    } else {
        (Vec::new(), botones)
    };
    row()
        .key(format!("error-{i}"))
        .role("listitem")
        .w_full()
        .py(10.0)
        .gap(16.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(p.texto.clone())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap()
                        .selectable(true),
                )
                .children((!p.detalle.is_empty()).then(|| {
                    text(p.detalle.clone())
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[1])
                        .wrap_anywhere()
                }))
                .children(ahora)
                .children(l.compacto.then(|| dato(l, cuando.clone()).max_lines(0)))
                .children(
                    (!debajo.is_empty())
                        .then(|| row().pt(4.0).gap(6.0).flex_wrap().children(debajo)),
                ),
        )
        .children((!al_lado.is_empty()).then(|| row().gap(6.0).shrink_by(0.0).children(al_lado)))
        .children((!l.compacto).then(|| {
            dato(l, cuando)
                .nowrap()
                .shrink_by(0.0)
                .font_features([(*b"tnum", 1)])
        }))
}
