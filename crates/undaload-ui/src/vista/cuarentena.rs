//! El cuadro de la cuarentena: qué se apartó, de dónde y por qué, y qué hacer con cada cosa.

use crate::idioma::text;
use rune::{El, ScrollSpec, col, row};
use rune_kit::{Button, ButtonVariant, ControlSize};
use undaload_engines::manager::Apartado;
use undaload_sources::texto::al_derecho;

use super::Lienzo;
use super::dialogos::{Partes, botones};
use super::piezas::{dato, linea, peligro};
use super::trama::{Agua, tramado};
use crate::cuarentena;
use crate::formato;
use crate::icons;
use crate::state::State;

/// Lo que ocupa la lista como mucho: con más, se desplaza.
const ALTO: f32 = 360.0;

pub(super) fn cuadro(s: &State, l: &Lienzo, devolver: Option<&Apartado>) -> Partes {
    if let Some(cual) = devolver {
        return preguntar(l, cual);
    }
    let lista = s.apartados.as_deref().unwrap_or_default();
    let mut cuerpo = col().key("apartados").w_full();
    for (i, a) in lista.iter().enumerate() {
        if i > 0 {
            cuerpo = cuerpo.child(linea(l));
        }
        cuerpo = cuerpo.child(uno(l, i, a));
    }
    let cuerpo = if s.apartados.is_none() {
        dato(l, t!("Mirando la carpeta"))
    } else if lista.is_empty() {
        col()
            .key("sin-apartados")
            .w_full()
            .py(18.0)
            .gap(12.0)
            .items_center()
            .child(tramado(
                s,
                l,
                &icons::grande::SALUD,
                48.0,
                l.tk.tinta[0],
                (0.5, Agua::Marea),
                "cuarentena",
            ))
            .child(dato(l, t!("No hay nada apartado")))
    } else {
        col()
            .key("lista-apartados")
            .w_full()
            .max_h(l.k.text_size(ALTO))
            .scroll(ScrollSpec::default())
            .mask_fade_y(0.0, 0.05)
            .child(cuerpo)
    };
    (
        t!("Cuarentena"),
        t!(
            "Lo que el análisis tomó por malware. Aquí no puede hacer nada: no se abre ni se comparte."
        ),
        cuerpo,
        row().w_full().justify_end().child(
            Button::new(t!("Cerrar"))
                .on_press(|s: &mut State| s.dialogo = None)
                .build(&l.k)
                .key("cerrar-cuarentena"),
        ),
    )
}

fn uno(l: &Lienzo, i: usize, a: &Apartado) -> El {
    let nombre = nombre_de(a);
    let mut datos = vec![formato::tamano(a.tamano), formato::fecha(a.fecha)];
    if let Some(de) = &a.de
        && al_derecho(&de.titulo) != nombre
    {
        datos.insert(0, tf!("De «{}»", al_derecho(&de.titulo)));
    }
    let porque = a.de.as_ref().map_or_else(
        || t!("Se apartó con una versión anterior, que no apuntaba por qué").to_owned(),
        |de| de.motivo.clone(),
    );
    let (vuelve, sobra) = (a.clone(), a.clone());
    col()
        .key(format!("apartado-{i}"))
        .role("listitem")
        .w_full()
        .py(12.0)
        .gap(4.0)
        .child(
            text(nombre.clone())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap_anywhere()
                .max_lines(2)
                .help_when_truncated(nombre.clone()),
        )
        .child(text(porque).font(l.k.ty.text_small).color(l.tk.bad).wrap())
        .child(dato(l, datos.join(" · ")).max_lines(0))
        .child(
            row()
                .w_full()
                .gap(4.0)
                .justify_end()
                .child(
                    Button::new(t!("No es malware…"))
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut State| cuarentena::preguntar(s, vuelve.clone()))
                        .build(&l.k)
                        .label(crate::idioma::dicho(tf!(
                            "{nombre} no es malware: devolverlo a su sitio"
                        )))
                        .key(format!("devolver-{i}")),
                )
                .child(
                    Button::new(t!("Mover a la Papelera"))
                        .control_size(ControlSize::Small)
                        .skin(peligro(&l.k))
                        .on_press(move |s: &mut State| cuarentena::tirar(s, sobra.clone()))
                        .build(&l.k)
                        .label(crate::idioma::dicho(tf!("Mover {nombre} a la Papelera")))
                        .key(format!("tirar-{i}")),
                ),
        )
}

fn nombre_de(a: &Apartado) -> String {
    al_derecho(a.de.as_ref().map_or(&a.nombre, |d| &d.archivo))
}

fn preguntar(l: &Lienzo, a: &Apartado) -> Partes {
    let porque =
        a.de.as_ref()
            .map_or(t!("El análisis lo tomó por malware"), |d| {
                d.motivo.as_str()
            });
    (
        t!("¿Devolverlo a su sitio?"),
        t!(
            "Hazlo solo si sabes quién lo hizo y te fías. Si es malware de verdad, al abrirlo puede robar \
         tus claves o estropear tu Mac. No se volverá a apartar, y seguirá marcado como no fiable."
        ),
        col()
            .w_full()
            .gap(6.0)
            .child(
                text(nombre_de(a))
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[0])
                    .wrap_anywhere(),
            )
            .child(
                text(porque.to_owned())
                    .font(l.k.ty.text_small)
                    .color(l.tk.bad)
                    .wrap(),
            ),
        botones(
            l,
            Button::new(t!("Devolverlo de todos modos"))
                .skin(peligro(&l.k))
                .on_press(cuarentena::devolver)
                .build(&l.k)
                .key("devolver-ya"),
        ),
    )
}
