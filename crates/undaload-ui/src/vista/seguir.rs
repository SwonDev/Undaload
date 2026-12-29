//! Seguir: el bloque del lateral, el cuadro para decir a quién, el botón de la ficha y los avisos de
//! obras nuevas.

use crate::idioma::text;
use rune::{El, Tx, col, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, TextInput};

use super::Lienzo;
use super::dialogos::{Partes, botones, hueco};
use super::marea::olita;
use super::piezas::{dato, principal};
use crate::icons;
use crate::personas::{self, Estreno, Paso, Salida};
use crate::state::{Dialogo, Resultado, State};
use crate::vista::piezas::Dice as _;

/// El cuadro de «a quién seguir».
pub(super) fn cuadro(s: &State, l: &Lienzo) -> Partes {
    let Some(Dialogo::Seguir {
        texto,
        paso,
        desde_el_chat,
    }) = &s.dialogo
    else {
        return ("", "", el_vacio(), el_vacio());
    };
    let mut cuerpo = col().w_full().gap(10.0).child(hueco(
        l,
        TextInput::new(texto)
            .plain()
            .label(t!("Nombre de quien quieres seguir"))
            .placeholder(super::piezas::ayuda(t!(
                "Una escritora, un grupo, quien dirige, un canal"
            )))
            .width(None)
            .on_edit(|s: &mut State| match &mut s.dialogo {
                Some(Dialogo::Seguir { texto, .. }) => texto,
                _ => &mut s.consulta,
            })
            .on_submit(|s: &mut State, _: &mut Tx| preguntar(s))
            .build(&l.k)
            .key("seguir-nombre"),
    ));
    cuerpo = match paso {
        Paso::Escribir => cuerpo,
        Paso::Averiguando => cuerpo.child(
            row()
                .gap(10.0)
                .items_center()
                .child(olita(l))
                .child(dato(l, t!("Mirando quién es"))),
        ),
        Paso::Fallo(motivo) => cuerpo.child(dato(l, motivo.clone()).color(l.tk.bad).max_lines(0)),
        Paso::Elegir(fichas) => cuerpo
            .child(
                dato(
                    l,
                    if *desde_el_chat {
                        t!("¿A quién sigo?")
                    } else {
                        t!("Hay más de una persona con ese nombre. ¿Cuál es?")
                    },
                )
                .max_lines(0),
            )
            .children(desde_el_chat.then(|| como_serie(l, texto.text.trim())))
            .children(fichas.iter().enumerate().map(|(i, ficha)| {
                let elegida = ficha.clone();
                row()
                    .key(format!("ficha-{i}"))
                    .role("button")
                    .label(crate::idioma::dicho(tf!(
                        "Seguir a {}: {}",
                        ficha.nombre,
                        personas::dato_dicho(&ficha.dato)
                    )))
                    .w_full()
                    .px(12.0)
                    .py(8.0)
                    .gap(10.0)
                    .items_center()
                    .radius(l.tk.r_ctl)
                    .fill(l.tk.fill[0])
                    .hover_fill(l.tk.fill[1])
                    .press_scale(0.98)
                    .on_press(move |s: &mut State| personas::seguir(s, &elegida))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(
                                text(ficha.nombre.clone())
                                    .font(l.k.ty.ui)
                                    .color(l.tk.tinta[0])
                                    .truncate(),
                            )
                            .child(dato(l, personas::dato_dicho(&ficha.dato)).max_lines(0)),
                    )
            })),
    };
    let pie = botones(
        l,
        Button::new(t!("Seguir"; "a alguien"))
            .skin(principal(&l.k, &l.tk))
            .disabled(*paso == Paso::Averiguando || texto.text.trim().is_empty())
            .on_press(preguntar)
            .build(&l.k)
            .key("seguir-buscar"),
    );
    (
        t!("Seguir a alguien"),
        t!("Te aviso cuando saque algo nuevo."),
        cuerpo,
        pie,
    )
}

/// Lo pedido hablando puede ser el nombre de una serie.
fn como_serie(l: &Lienzo, nombre: &str) -> El {
    let serie = nombre.to_owned();
    Button::new(crate::idioma::dicho(tf!("La serie «{nombre}»")))
        .icon(&icons::SERIE)
        .on_press(move |s: &mut State| {
            s.dialogo = None;
            crate::runtime::seguir_serie(s, serie.clone());
        })
        .build(&l.k)
        .key("como-serie")
        .w_full()
}

fn el_vacio() -> El {
    rune::el()
}

fn preguntar(s: &mut State) {
    if let Some(Dialogo::Seguir { texto, .. }) = &s.dialogo {
        let nombre = texto.text.clone();
        personas::averiguar(s, &nombre, None);
    }
}

/// El botón de la ficha para seguir a quien firma lo que se está mirando.
pub(super) fn de_la_ficha(s: &State, l: &Lienzo, r: &Resultado) -> Option<El> {
    let (clase, nombre) = personas::firmado_por(r)?;
    let seguida = personas::seguida(s, &nombre, clase).map(|p| p.id.clone());
    let (icono, dicho) = match &seguida {
        Some(_) => (&icons::lleno::CAMPANA, tf!("Dejar de seguir a {nombre}")),
        None => (&icons::CAMPANA, tf!("Seguir a {nombre}")),
    };
    Some(
        col()
            .key("seguir-persona-ficha")
            .w_full()
            .gap(4.0)
            .items_center()
            .child(
                Button::new(crate::idioma::dicho(dicho))
                    .icon(icono)
                    .on_press(move |s: &mut State| match &seguida {
                        Some(id) => personas::dejar(s, id),
                        None => personas::averiguar(s, &nombre, Some(clase)),
                    })
                    .build(&l.k)
                    .key("seguir-persona")
                    .w_full(),
            )
            .child(dato(l, t!("Te aviso cuando saque algo nuevo")).max_lines(0)),
    )
}

/// Lo que se sigue de personas y canales, en Ajustes. Solo cuando no se ve el lateral, que ya lo
/// enseña.
pub(super) fn en_ajustes(s: &State, l: &Lienzo) -> Option<El> {
    if !l.compacto && !s.preferencias.lateral_cerrado {
        return None;
    }
    let cabecera = row()
        .w_full()
        .py(8.0)
        .gap(12.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(t!("Autores, artistas, canales y juegos"))
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .wrap(),
                )
                .child(dato(l, t!("Te aviso cuando saquen algo nuevo")).max_lines(0)),
        )
        .child(
            Button::new(t!("Seguir a alguien"))
                .on_press(personas::abrir)
                .build(&l.k)
                .key("seguir-desde-ajustes"),
        );
    let gente = s.preferencias.personas.iter().map(|p| {
        let id = p.id.clone();
        let porque = s
            .motivos_seguido
            .get(&p.id)
            .map_or_else(|| personas::dato_dicho(&p.dato), |m| m.frase());
        row()
            .key(format!("seguida-{}", p.id))
            .w_full()
            .py(4.0)
            .gap(12.0)
            .items_center()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(
                        text(p.nombre.clone())
                            .font(l.k.ty.ui)
                            .color(l.tk.tinta[0])
                            .truncate(),
                    )
                    .child(dato(l, porque).max_lines(0)),
            )
            .child(
                Button::new(t!("Dejar de seguir"))
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut State| personas::dejar(s, &id))
                    .build(&l.k)
                    .key("dejar")
                    .label(crate::idioma::dicho(tf!("Dejar de seguir a {}", p.nombre))),
            )
    });
    Some(
        col()
            .key("personas-seguidas")
            .w_full()
            .child(cabecera)
            .children(gente),
    )
}

/// Una obra nueva, con su botón.
pub(super) fn aviso(l: &Lienzo, e: &Estreno) -> El {
    let (obra, descartar) = (e.obra.clone(), e.obra.clone());
    let (boton, pie) = match e.salida {
        Salida::Copia(_) | Salida::Pagina(_) => (
            t!("Descargar"),
            personas::que_ha_salido(&e.persona, e.clase),
        ),
        Salida::Buscar(_) => (t!("Buscar"), t!("Aún sin copias")),
        Salida::Juego(_) => (t!("Ver"), personas::de_que(e.clase)),
    };
    let dicho = tf!("{boton} «{}», de {}", e.titulo, e.de);
    row()
        .key(format!("estreno-{}", e.obra))
        .w_full()
        .py(6.0)
        .gap(12.0)
        .items_center()
        .child(icon(&icons::CAMPANA, 16.0).color(l.tk.accent))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(e.titulo.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(dato(l, format!("{pie} · {}", e.de)).truncate()),
        )
        .child(
            Button::new(crate::idioma::dicho(boton))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut State| personas::hacer(s, &obra))
                .build(&l.k)
                .key("hacer")
                .label(crate::idioma::dicho(dicho)),
        )
        .child(
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .dice_corto(
                    t!("Descartar"),
                    tf!("Descartar «{}», de {}", e.titulo, e.de),
                )
                .on_press(move |s: &mut State| crate::novedades::descartar_obra(s, &descartar))
                .build(&l.k)
                .key("descartar"),
        )
}
