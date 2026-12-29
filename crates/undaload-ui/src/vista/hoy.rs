//! El cuadro de «¿Qué veo hoy?»: cuánto rato hay y tres propuestas como mucho, la primera con el botón lleno.

use crate::idioma::text;
use rune::{El, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant};

use super::Lienzo;
use super::dialogos::{Partes, pie};
use super::piezas::{dato, principal, ver};
use super::tira::{self, Cabida};
use crate::hoy::{self, De, Hoy, Propuesta, Rato};
use crate::state::{Pantalla, State};

const PORTADA: [f32; 2] = [46.0, 66.0];

pub(super) fn cuadro(s: &State, l: &Lienzo, h: &Hoy) -> Partes {
    let nombres = Rato::TODOS.map(Rato::nombre);
    let puesto = Rato::TODOS.iter().position(|r| *r == h.rato);
    let ancho = (l.ancho - 92.0).min(l.k.text_size(420.0));
    let rato = tira::elegir(
        l,
        t!("Cuánto rato tienes"),
        &nombres,
        None,
        puesto,
        Cabida::Todo(ancho),
        |s: &mut State, i, _| hoy::con_rato(s, Rato::TODOS[i]),
    );
    let lista = if h.hay.is_empty() {
        let dicho = match h.rato {
            Rato::DaIgual => t!("No te queda nada por ver de lo que tienes"),
            _ => t!("Nada de lo que tienes cabe en ese rato, o no se sabe lo que dura"),
        };
        dato(l, dicho)
            .key("nada-que-ver")
            .role("status")
            .max_lines(0)
            .py(18.0)
    } else {
        let hay = h.hay.iter().enumerate();
        col()
            .key("propuestas")
            .role("list")
            .label(t!("Propuestas"))
            .w_full()
            .gap(4.0)
            .children(hay.map(|(i, p)| una(s, l, i, p)))
    };
    let cuerpo = col().w_full().gap(14.0).child(rato).child(lista);
    let cerrar = Button::new(t!("Cerrar"))
        .variant(ButtonVariant::Ghost)
        .on_press(|s: &mut State| s.dialogo = None)
        .build(&l.k)
        .key("cerrar-hoy");
    let sigue = if h.hay.is_empty() {
        Button::new(t!("Buscar algo"))
            .on_press(|s: &mut State| {
                s.dialogo = None;
                s.ir_a(Pantalla::Buscar);
            })
            .build(&l.k)
            .key("buscar-algo")
    } else {
        Button::new(t!("Otras"))
            .disabled(!h.hay_mas)
            .on_press(hoy::otras)
            .build(&l.k)
            .key("otras-propuestas")
    };
    (
        t!("¿Qué veo hoy?"),
        t!("De lo que ya tienes, por lo que dejaste a medias y lo que te ha gustado."),
        cuerpo,
        pie(l, vec![cerrar], sigue),
    )
}

fn una(s: &State, l: &Lienzo, i: usize, p: &Propuesta) -> El {
    let de = p.de.clone();
    let boton = ver(match p.de {
        De::Seguir(_) => t!("Seguir"; "lo que está parado").to_owned(),
        De::Suya(_) => t!("Ver"; "un vídeo").to_owned(),
    });
    let boton = if i == 0 {
        boton.skin(principal(&l.k, &l.tk))
    } else {
        boton
    };
    let boton = boton
        .on_press(move |s: &mut State, tx: &mut Tx| hoy::ver(s, &de, tx))
        .build(&l.k)
        .label(crate::idioma::dicho(tf!("Ver {}", p.titulo)))
        .key(format!("ver-propuesta-{i}"));
    row()
        .key(format!("propuesta-{i}"))
        .role("listitem")
        .w_full()
        .py(6.0)
        .gap(14.0)
        .items_center()
        .child(portada(s, l, p))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(p.titulo.clone())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap()
                        .max_lines(2),
                )
                .child(
                    dato(l, p.por_que.clone())
                        .font_features([(*b"tnum", 1)])
                        .wrap()
                        .max_lines(2),
                ),
        )
        .child(boton)
}

fn portada(s: &State, l: &Lienzo, p: &Propuesta) -> El {
    let suya = match &p.de {
        De::Suya(id) => super::biblioteca::miniatura_de(s, l, *id, PORTADA),
        De::Seguir(_) => None,
    };
    let suya = suya.unwrap_or_else(|| {
        let obra = crate::estampas::obra(undaload_sources::Category::Movies, &p.titulo);
        let tema = super::portadas::Tema::de(obra, &p.titulo);
        super::portadas::portada(s, l, tema, PORTADA, l.tk.r_chip)
    });
    el().shrink_by(0.0).a11y_hidden().inert().child(suya)
}
