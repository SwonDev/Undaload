//! Qué abre Undaload con doble clic, familia a familia.

use rune::{El, col, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize};
use undaload_engines::formatos::finder::Grupo;

use super::{fila, lista, listo};
use crate::icons;
use crate::llegar::por_defecto::{self, Familia};
use crate::state::State;
use crate::vista::Lienzo;
use crate::vista::dialogos::Partes;
use crate::vista::juegos::parrafo;
use crate::vista::marea::olita;
use crate::vista::piezas::{dato, esperando};

pub(super) fn partes(s: &State, l: &Lienzo) -> Partes {
    let cuerpo = match &s.llegar.por_defecto.familias {
        None => esperando(l, t!("Mirando con qué se abre cada cosa")),
        Some(familias) => col()
            .w_full()
            .gap(12.0)
            .child(lista(
                l,
                "familias",
                t!("Qué abre Undaload con doble clic"),
                familias.iter().map(|f| de_familia(s, l, f)),
            ))
            .child(parrafo(
                l,
                t!("Para texto y código, usa «Abrir con» en el Finder: se editan en otra app."),
            )),
    };
    (
        t!("Abrir con doble clic"),
        t!("Elige qué abre Undaload desde el Finder. Los archivos se quedan donde están."),
        cuerpo,
        listo(l),
    )
}

fn de_familia(s: &State, l: &Lienzo, f: &Familia) -> El {
    let grupo = f.grupo;
    let nombre = grupo.nombre();
    let quien = if f.nuestra {
        row()
            .gap(6.0)
            .items_center()
            .child(icon(&icons::HECHO, 13.0).color(l.tk.ok))
            .child(dato(l, t!("Undaload")))
    } else if grupo == Grupo::Oficina {
        dato(l, tf!("{}. Aquí se ven, pero no se editan", f.quien())).max_lines(0)
    } else {
        dato(l, f.quien()).truncate()
    };
    let antes = por_defecto::habia(s, f).filter(|_| f.nuestra);
    let trabajando = s.llegar.por_defecto.en_marcha;
    let mando = if trabajando == Some(grupo) {
        Some(olita(l))
    } else if let Some(antes) = antes {
        Some(
            Button::new(crate::idioma::dicho(tf!("Volver a {}", antes.nombre)))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .disabled(trabajando.is_some())
                .on_press(move |s: &mut State| por_defecto::volver(s, grupo))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!(
                    "{nombre}: volver a {}",
                    antes.nombre
                )))
                .key(format!("volver-{}", grupo.id())),
        )
    } else if f.nuestra {
        None
    } else {
        Some(
            Button::new(t!("Usar Undaload"))
                .control_size(ControlSize::Small)
                .disabled(trabajando.is_some())
                .on_press(move |s: &mut State| por_defecto::poner(s, grupo))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("{nombre}: usar Undaload")))
                .key(format!("usar-{}", grupo.id())),
        )
    };
    fila(l, format!("familia-{}", grupo.id()), nombre, quien, mando)
}
