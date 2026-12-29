//! Los cuadros de llegar a todo desde el Mac.

mod analizar;
pub(super) mod apps;
mod arranque;
mod desde_fuera;
pub(super) mod opinion;
mod por_defecto;

use crate::idioma::text;
use rune::{El, ScrollSpec, col, row};
use rune_kit::{Button, ControlSize};

use super::Lienzo;
use super::dialogos::Partes;
use super::piezas::principal;
use crate::llegar::Cuadro;
use crate::llegar::atajos::{self, No};
use crate::state::State;

pub(super) fn partes(s: &State, l: &Lienzo, cuadro: &Cuadro) -> Partes {
    match cuadro {
        Cuadro::PorDefecto => por_defecto::partes(s, l),
        Cuadro::DesdeCualquierApp => desde_fuera::partes(s, l),
        Cuadro::Analizar => analizar::partes(s, l),
        Cuadro::Apps => apps::todas(s, l),
        Cuadro::QuitarApp => apps::quitar(s, l),
        Cuadro::Restos => apps::restos(s, l),
        Cuadro::Arranque => arranque::partes(s, l),
    }
}

/// En qué paso está: al pasar a otro, el cuadro cambia entero.
pub(super) fn cara(s: &State, cuadro: &Cuadro) -> String {
    let a = &s.llegar;
    match cuadro {
        Cuadro::Analizar => a.examen.en_marcha.is_some().to_string(),
        Cuadro::QuitarApp => format!("{:?}", std::mem::discriminant(&a.apps.paso)),
        Cuadro::Apps => a.apps.lista.is_some().to_string(),
        Cuadro::Restos => a.apps.huerfanos.is_some().to_string(),
        Cuadro::Arranque => a.arranque.is_some().to_string(),
        Cuadro::PorDefecto => a.por_defecto.familias.is_some().to_string(),
        Cuadro::DesdeCualquierApp => String::new(),
    }
}

/// Las filas de un cuadro, que se desplazan si no caben.
fn lista(l: &Lienzo, clave: &'static str, nombre: &str, filas: impl IntoIterator<Item = El>) -> El {
    col()
        .key(clave)
        .role("list")
        .label(crate::idioma::dicho(nombre.to_owned()))
        .w_full()
        .max_h((l.alto - 300.0).clamp(180.0, 460.0))
        .scroll(ScrollSpec::default())
        .mask_fade_y(0.0, 0.05)
        .children(filas)
}

/// Una fila: qué es, algo que contar de ello y lo que se puede hacer.
fn fila(l: &Lienzo, clave: String, nombre: &str, nota: El, mando: Option<El>) -> El {
    let textos = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(nombre.to_owned())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .truncate(),
        )
        .child(nota);
    row()
        .key(clave)
        .role("listitem")
        .w_full()
        .min_h(l.fila(48.0))
        .py(l.aire(6.0))
        .pr(8.0)
        .gap(14.0)
        .items_center()
        .child(textos)
        .children(mando)
}

/// Lo elegido vale desde que se pulsa: solo queda cerrar.
fn listo(l: &Lienzo) -> El {
    row().w_full().justify_end().child(
        Button::new(t!("Listo"))
            .skin(principal(&l.k, &l.tk))
            .on_press(|s: &mut State| s.dialogo = None)
            .build(&l.k)
            .key("listo"),
    )
}

/// Mientras no hay nada elegido no hay nada listo: solo se cierra.
fn cerrar(l: &Lienzo) -> El {
    row().w_full().justify_end().child(
        Button::new(t!("Cerrar"))
            .on_press(|s: &mut State| s.dialogo = None)
            .build(&l.k)
            .key("listo"),
    )
}

/// Por qué no vale una tecla y, si es de otra cosa, quitársela.
pub(super) fn ayuda_de(l: &Lienzo, no: &No) -> El {
    row()
        .key("atajo-no-vale")
        .role("alert")
        .w_full()
        .gap(10.0)
        .items_center()
        .child(
            text(no.texto.clone())
                .font(l.k.ty.text_small)
                .color(l.tk.warn)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
        .children(no.de.is_some().then(|| {
            Button::new(t!("Ponerlo aquí"))
                .control_size(ControlSize::Small)
                .on_press(atajos::quitarselo)
                .build(&l.k)
                .key("quitarselo")
        }))
}
