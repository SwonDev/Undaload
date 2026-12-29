//! La letra, que sigue a la canción, y los capítulos de un audiolibro.

use crate::idioma::text;
use rune::{El, ScrollSpec, TextStyle, col, el, row};
use rune_kit::Button;

use super::super::Lienzo;
use super::una_parada;
use crate::formato;
use crate::musica::{self, DeDonde};
use crate::reproduccion::{self, Viendo};
use crate::state::State;

/// Lo que suena es un libro, o algo con capítulos: se enseñan en lugar de la letra.
pub(super) fn hay_capitulos(s: &State) -> bool {
    musica::capitulo(s).is_some()
}

/// De dónde ha salido la letra, y si se busca fuera.
pub(super) fn de_donde(s: &State, l: &Lienzo) -> Option<El> {
    if hay_capitulos(s) {
        return None;
    }
    let que = match s.musica.letra.de? {
        DeDonde::AlLado => t!("De un .lrc junto a la canción"),
        DeDonde::Dentro => t!("Venía en la canción"),
    };
    Some(
        text(que)
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .truncate(),
    )
}

/// Lo que mide el verso que se canta: crece con la ventana, para leerlo de lejos, o con la letra elegida, lo que más dé.
fn cuerpo(l: &Lienzo) -> f32 {
    let (por_ventana, de_serie) = if l.compacto {
        // Con poco alto, antes que se vean varios.
        (if l.alto < 560.0 { 20.0 } else { 24.0 }, 20.0)
    } else {
        // Más grande, un verso corriente ya no cabe en un renglón y al cantarse mueve a los demás.
        ((l.ancho * 0.025).min(l.alto * 0.042).min(34.0), 25.0)
    };
    por_ventana.max(l.k.text_size(de_serie))
}

/// Los versos. Con tiempos, el que se canta manda y los demás esperan; al pulsar uno se va a él.
pub(super) fn letra(s: &State, l: &Lienzo) -> El {
    let puesta = &s.musica.letra;
    if puesta.vacio() {
        return sin_letra(s, l);
    }
    let sigue = puesta.letra.con_tiempos();
    let grande = cuerpo(l);
    let menor = grande * 0.82;
    let lista = col()
        .key("letra")
        .role("region")
        .label(t!("Letra"; "de una canción"))
        .w_full()
        .h_full()
        .pr(12.0)
        .pt(18.0)
        .pb(l.alto * 0.3)
        .scroll(ScrollSpec::default())
        .mask_fade_y(0.06, 0.12);
    let mut versos = col().w_full().gap(if sigue { 13.0 } else { 7.0 });
    for (i, v) in puesta.letra.0.iter().enumerate() {
        let ahora = puesta.verso == Some(i);
        let texto = if v.texto.is_empty() {
            if sigue { "· · ·" } else { " " }
        } else {
            &v.texto
        };
        let mut linea = text(texto.to_owned())
            .key(format!("verso-{i}"))
            .w_full()
            .wrap();
        linea = if sigue {
            // Todas miden lo mismo: al cambiar de verso no se mueve ninguna de sitio.
            linea
                .font(TextStyle::new(
                    if ahora { grande } else { menor },
                    if ahora { 650.0 } else { 500.0 },
                ))
                .color(if ahora {
                    l.tk.tinta[0]
                } else {
                    l.tk.tinta[0].alpha(if l.tk.vista.contraste { 0.72 } else { 0.50 })
                })
        } else {
            linea
                .font(TextStyle::new((grande * 0.62).max(16.0), 500.0))
                .color(l.tk.tinta[0])
                .selectable(true)
        };
        if let Some(desde) = v.desde {
            linea = linea
                .role("button")
                .label(crate::idioma::dicho(tf!(
                    "{texto}, en {}",
                    formato::reloj(desde as u64)
                )))
                .focusable(true)
                .on_press(move |s: &mut State| reproduccion::ir_a(s, desde, true));
            if ahora {
                linea = linea.current(rune::Current::Location);
            }
        }
        versos = versos.child(linea);
    }
    if sigue {
        versos = una_parada(versos, "letra");
    }
    crate::menus::con_su_texto(lista.child(versos))
}

/// Sin letra: por qué, y qué se puede hacer.
fn sin_letra(s: &State, l: &Lienzo) -> El {
    let buscando = s.musica.letra.buscando;
    let titulo = if buscando {
        t!("Buscando la letra")
    } else {
        t!("Esta canción no trae letra")
    };
    col()
        .key("sin-letra")
        .w_full()
        .h_full()
        .gap(8.0)
        .justify_center()
        .live_region(rune::LiveRegion::Polite)
        .child(
            text(titulo)
                .font(TextStyle::new(20.0, 600.0))
                .color(l.tk.tinta[0])
                .wrap(),
        )
        .children((!buscando).then(|| {
            text(t!(
                "Puedes escribirla en sus etiquetas, o dejar al lado un .lrc con su mismo nombre."
            ))
            .font(l.k.ty.body)
            .color(l.tk.tinta[1])
            .wrap()
            .max_w(420.0)
        }))
}

/// Los capítulos, con el de ahora marcado y lo que dura cada uno.
pub(super) fn capitulos(s: &State, l: &Lienzo, v: &Viendo) -> El {
    let actual = musica::capitulo(s).map(|(i, _)| i);
    let lista = col()
        .key("capitulos")
        .role("list")
        .label(t!("Capítulos"))
        .w_full()
        .h_full()
        .pb(24.0)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(28.0);
    let mut filas = col().w_full();
    for (i, c) in v.capitulos.iter().enumerate() {
        let desde = c.desde;
        let hasta = v.capitulos.get(i + 1).map(|c| c.desde).or(v.duracion);
        let ahora = actual == Some(i);
        let titulo = c
            .titulo
            .clone()
            .unwrap_or_else(|| tf!("Capítulo {}", i + 1));
        let dura = hasta.map(|h| formato::reloj((h - desde).max(0.0) as u64));
        let dicho = format!(
            "{}. {titulo}, {}",
            i + 1,
            dura.as_deref().unwrap_or_default()
        );
        let mut fila = row()
            .key(format!("capitulo-{i}"))
            .role("button")
            .label(crate::idioma::dicho(dicho))
            .w_full()
            .min_h(l.k.text_size(42.0))
            .px(10.0)
            .gap(12.0)
            .items_center()
            .radius(l.tk.r_ctl)
            .on_press(move |s: &mut State| reproduccion::ir_a(s, desde, true))
            .child(
                text((i + 1).to_string())
                    .font(l.k.ty.text_small)
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[1])
                    .w(26.0),
            )
            .child(
                text(titulo)
                    .font(if ahora { l.k.ty.ui_medium } else { l.k.ty.ui })
                    .color(if ahora { l.tk.accent } else { l.tk.tinta[0] })
                    .truncate()
                    .grow(1.0),
            )
            .children(dura.map(|d| {
                text(d)
                    .font(l.k.ty.text_small)
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[1])
            }));
        fila = if ahora {
            fila.fill(l.tk.accent.alpha(0.13))
                .current(rune::Current::Location)
        } else {
            fila.hover_fill(l.tk.fill[0])
        };
        filas = filas.child(fila);
    }
    let lista = lista.child(una_parada(filas, "capitulos"));
    let paso = |nombre: &'static str, tecla: &'static str, clave: &'static str, cuanto: isize| {
        Button::new(crate::idioma::dicho(nombre))
            .on_press(move |s: &mut State| musica::saltar_capitulo(s, cuanto))
            .build(&l.k)
            .help(crate::idioma::dicho(tecla))
            .key(clave)
    };
    col()
        .w_full()
        .h_full()
        .gap(6.0)
        .child(el().w_full().grow(1.0).min_h(0.0).child(lista))
        .child(
            row()
                .w_full()
                .flex_wrap()
                .gap(6.0)
                .child(paso(
                    t!("Capítulo anterior"),
                    t!("Tecla ["),
                    "capitulo-anterior",
                    -1,
                ))
                .child(paso(
                    t!("Capítulo siguiente"),
                    t!("Tecla ]"),
                    "capitulo-siguiente",
                    1,
                )),
        )
}
