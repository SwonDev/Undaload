//! La cola: lo que suena y lo que viene, que se ordena arrastrando o con el teclado.

use crate::idioma::text;
use rune::{Drag, El, Key, KeyEvent, Phase, ScrollSpec, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant};

use super::super::Lienzo;
use super::super::piezas::cuenta;
use super::super::vidrio::de_vidrio;
use super::{caratula, de_la_fila, es_la_fila, recoge_clics, una_parada};
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::musica::{self, cola::Tema};
use crate::state::State;
use crate::vista::piezas::Dice as _;

/// Alto de cada una.
const FILA: f32 = 50.0;
/// Con más de estas se pintan solo las que se ven.
const VIRTUAL: usize = 80;
/// Lo que mide desplegada sobre la barra.
const ANCHO: f32 = 320.0;

/// Cuánto queda y el botón de vaciarla.
pub(super) fn cabecera(s: &State, l: &Lienzo, con_tiempo: bool) -> Option<El> {
    let cola = &s.musica.cola;
    let falta = cola.dura_lo_que_falta();
    if cola.quedan() == 0 {
        return None;
    }
    Some(
        row()
            .gap(8.0)
            .items_center()
            .children((con_tiempo && falta > 0.0).then(|| {
                text(tf!("Quedan {}", formato::duracion(falta as u64)))
                    .font(l.k.ty.text_small)
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[1])
            }))
            .child(
                Button::new(t!("Limpiar"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(musica::limpiar_cola)
                    .build(&l.k)
                    .label(t!("Quitar de la cola todo menos lo que suena"))
                    .key("limpiar-cola"),
            ),
    )
}

/// Encima de la barra.
pub(super) fn desplegada(s: &State, l: &Lienzo, derecha: f32, abajo: f32) -> El {
    let l = &l.en_vidrio();
    let ancho = ANCHO.min(l.ancho - 16.0);
    let cuantas = (s.musica.cola.quedan() + 1) as f32;
    let alto =
        (cuantas * l.k.text_size(FILA) + 8.0).min((l.alto - abajo - 130.0).clamp(160.0, 420.0));
    de_vidrio(
        l,
        16.0,
        col()
            .w(ancho)
            .pt(12.0)
            .pb(8.0)
            .px(8.0)
            .gap(6.0)
            .child(recoge_clics())
            .child(
                row()
                    .w_full()
                    .px(8.0)
                    .h(28.0)
                    .items_center()
                    .gap(6.0)
                    .child(
                        text(t!("A continuación"))
                            .role("heading")
                            .font(l.k.ty.ui_medium)
                            .color(l.tk.tinta[0]),
                    )
                    .child(cuenta(l, s.musica.cola.quedan()).grow(1.0))
                    .children(cabecera(s, l, false)),
            )
            .child(
                el().w_full()
                    .h(alto)
                    .child(lista(s, l, "cola-barra", s.musica.cola.puesto()).h_full()),
            ),
    )
    .key("cola-desplegada")
    .role("dialog")
    .label(t!("Cola"))
    .modal(false, |s: &mut State| s.musica.desplegado = None)
    .pin(None, None, Some(derecha), Some(abajo))
}

/// Las canciones, una por fila, desde la de ese puesto.
pub(super) fn lista(s: &State, l: &Lienzo, clave: &'static str, desde: usize) -> El {
    let temas = &s.musica.cola.temas()[desde.min(s.musica.cola.temas().len())..];
    let fila_alta = l.k.text_size(FILA);
    let base = col()
        .key(clave)
        .role("list")
        .label(t!("Cola"))
        .w_full()
        .scroll(ScrollSpec::default())
        .mask_fade_y(0.0, 0.03);
    if temas.len() > VIRTUAL {
        let lienzo = l.clone();
        return base.child(una_parada(
            col()
                .w_full()
                .growth(rune::GrowthSpec::default())
                .virtual_rows(
                    temas.len(),
                    fila_alta,
                    move |s: &State, i| {
                        let n = s.musica.cola.temas().get(desde + i).map_or(0, |t| t.n);
                        format!("en-cola-{n}").into()
                    },
                    move |s: &State, i| match s.musica.cola.temas().get(desde + i) {
                        Some(t) => fila(s, &lienzo, clave, desde, i, t),
                        None => el(),
                    },
                ),
            clave,
        ));
    }
    base.child(una_parada(
        col().w_full().children(
            temas
                .iter()
                .enumerate()
                .map(|(i, t)| fila(s, l, clave, desde, i, t))
                .collect::<Vec<_>>(),
        ),
        clave,
    ))
}

/// A qué puesto va la que se arrastra.
fn destino(de: usize, puntos: f32, alto: f32, cuantas: usize) -> usize {
    let pasos = (puntos / alto).round() as isize;
    de.saturating_add_signed(pasos)
        .min(cuantas.saturating_sub(1))
}

/// La fila `en` de la lista `cual`, que empieza en el puesto `desde` de la cola.
fn fila(s: &State, l: &Lienzo, cual: &'static str, desde: usize, en: usize, t: &Tema) -> El {
    let (n, i) = (t.n, desde + en);
    let alto = l.k.text_size(FILA);
    let puesto = s.musica.cola.puesto();
    let suena = i == puesto;
    let cuantas = s.musica.cola.temas().len();
    let activa = es_la_fila(s, cual, en, cuantas - desde);
    let arrastre = s.musica.vista.arrastre;
    // Las demás abren el hueco donde va a caer la que se lleva en la mano.
    let (corrida, en_la_mano) = match arrastre {
        Some((suya, _, puntos)) if suya == n => (puntos, true),
        Some((_, de, puntos)) => {
            let a = destino(de, puntos, alto, cuantas);
            let corrida = if de < i && i <= a {
                -alto
            } else if a <= i && i < de {
                alto
            } else {
                0.0
            };
            (corrida, false)
        }
        None => (0.0, false),
    };
    let pasada = i < puesto;
    let tinta = if suena {
        l.tk.accent
    } else {
        l.tk.tinta[usize::from(pasada)]
    };
    let dicho = format!(
        "{}. {}{}{}",
        i + 1,
        t.titulo,
        if t.artista.is_empty() {
            String::new()
        } else {
            format!(", {}", t.artista)
        },
        match (suena, musica::sonando(s)) {
            (true, true) => t!(". Suena ahora"),
            (true, false) => t!(". En pausa"),
            _ => "",
        }
    );
    let mover = move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
        // ⌥ con las flechas ordena, y suprimir quita: lo mismo que con el ratón.
        let a = match ev.key {
            Key::Up if ev.mods.alt => i.saturating_sub(1),
            Key::Down if ev.mods.alt => i + 1,
            Key::Backspace | Key::Delete => {
                musica::quitar_tema(s, n);
                return true;
            }
            _ => return false,
        };
        if a < s.musica.cola.temas().len() {
            musica::mover_tema(s, n, a);
            s.musica.vista.fila = (cual, a.saturating_sub(desde));
            tx.announce(tf!("Puesto {}", a + 1), rune::LiveRegion::Polite);
        }
        true
    };
    let asa = el()
        .key("asa")
        .w(24.0)
        .h(34.0)
        .center()
        .a11y_hidden()
        .group_opacity(
            if en_la_mano || l.tk.vista.contraste {
                1.0
            } else {
                0.65
            },
            1.0,
        )
        .child(icon(&icons::ASA, 16.0).color(l.tk.tinta[1]))
        .on_drag(
            move |s: &mut State, d: &mut Drag, tx: &mut Tx| match d.phase {
                Phase::Down => {
                    s.musica.vista.arrastre = Some((n, i, 0.0));
                    tx.instant();
                }
                Phase::Move => {
                    s.musica.vista.arrastre = Some((n, i, d.dy));
                }
                Phase::Up => {
                    s.musica.vista.arrastre = None;
                    let a = destino(i, d.dy, alto, s.musica.cola.temas().len());
                    if !d.cancelled() && a != i {
                        musica::mover_tema(s, n, a);
                    }
                    // Ya estaba donde cae: moverla otra vez sería verla dos veces.
                    tx.instant();
                }
            },
        );
    let mut pieza = row()
        .key(format!("en-cola-{n}"))
        .on_secondary_press(menus::al_pulsar(Sobre::Tema(n)))
        .role("listitem")
        .label(crate::idioma::dicho(t.titulo.clone()))
        .w_full()
        .h(alto)
        .pl(8.0)
        .pr(4.0)
        .gap(10.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .focusable(false)
        .on_press(move |s: &mut State| musica::ir_a_tema(s, n))
        .child(
            caratula(s, l, Some(&t.pieza.ruta), &t.titulo, 34.0, 6.0).opacity(if pasada {
                0.55
            } else {
                1.0
            }),
        )
        .child(
            col()
                .key("ir-a-esta")
                .role("button")
                .label(crate::idioma::dicho(dicho))
                .focusable(true)
                .focus_ring(2.0, 2.0, l.tk.accent)
                .radius(l.tk.r_chip)
                .on_key(mover)
                .on_press(move |s: &mut State| musica::ir_a_tema(s, n))
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(t.titulo.clone())
                        .font(l.k.ty.ui_medium)
                        .color(tinta)
                        .truncate_middle(),
                )
                .children((!t.artista.is_empty()).then(|| {
                    text(t.artista.clone())
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[1])
                        .truncate()
                })),
        )
        .children(t.dura.map(|d| {
            text(formato::reloj(d as u64))
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[1])
        }));
    pieza = if suena {
        pieza.fill(l.tk.accent.alpha(0.13))
    } else {
        pieza.hover_fill(l.tk.fill[1]).child(de_la_fila(
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::GhostMuted)
                .dice_corto(
                    t!("Quitar de la cola"),
                    tf!("Quitar {} de la cola", t.titulo),
                )
                .on_press(move |s: &mut State| musica::quitar_tema(s, n))
                .build(&l.k)
                .key("quitar-de-la-cola"),
            activa,
        ))
    };
    let pieza = pieza.child(asa);
    if en_la_mano {
        // Sigue al dedo sin muelle, y por encima de las demás.
        pieza
            .offset(0.0, corrida)
            .offset_motion(rune::Anim::INSTANT)
            .fill(l.tk.bg[2])
            .shadow(6.0, 18.0, rune::Color::BLACK.alpha(0.35))
            .paint_order(1)
    } else {
        pieza
            .offset(0.0, corrida)
            .offset_motion(rune::Spring::new(0.26, 0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::destino;

    #[test]
    fn cae_en_el_hueco_mas_cercano_y_nunca_fuera() {
        assert_eq!(destino(2, 0.0, 50.0, 5), 2);
        assert_eq!(destino(2, 30.0, 50.0, 5), 3);
        assert_eq!(destino(2, -24.0, 50.0, 5), 2);
        assert_eq!(destino(2, -900.0, 50.0, 5), 0);
        assert_eq!(destino(2, 900.0, 50.0, 5), 4);
        assert_eq!(destino(0, 0.0, 50.0, 0), 0);
    }
}
