//! Los momentos del vídeo que se señala, sobre su portada o, donde es demasiado pequeña, en una hoja junto a su fila.

use rune::{Anim, Color, Curve, Easing, El, SurfaceFit, Transition, Tx, col, el};

use super::Lienzo;
use super::vidrio::de_vidrio;
use crate::hojear::{self, Cual, Hoja};
use crate::state::State;

/// Lo que tarda en fundirse un momento con el siguiente.
const FUNDIDO: f32 = 0.28;
/// La rayita que dice por dónde va.
const RAYA: f32 = 2.0;
/// La hoja que sale junto a una fila.
const HOJA: [f32; 2] = [240.0, 135.0];

/// La portada de un vídeo, que al señalarla enseña sus momentos. `cual` es nada si no se puede hojear.
pub(super) fn portada(
    s: &State,
    l: &Lienzo,
    pieza: El,
    cual: Option<Cual>,
    donde: &'static str,
    [ancho, alto]: [f32; 2],
    radio: f32,
) -> El {
    if cual.is_none() {
        return pieza;
    }
    let marco = el().key("hojear").w(ancho).h(alto).child(pieza);
    sobre(s, l, marco, cual, donde, radio)
}

/// Lo mismo sobre un marco que ya tiene su imagen puesta.
pub(super) fn sobre(
    s: &State,
    l: &Lienzo,
    marco: El,
    cual: Option<Cual>,
    donde: &'static str,
    radio: f32,
) -> El {
    let Some(cual) = cual else { return marco };
    let hoja = s.hojeo.hoja(&cual, donde);
    let encima = hoja.map(|h| momentos(s, l, &h, radio));
    al_senalar(marco.children(encima), cual, donde, false)
}

/// Una fila cuya portada es demasiado pequeña: sus momentos salen en la hoja.
pub(super) fn fila(s: &State, fila: El, cual: Option<Cual>, donde: &'static str) -> El {
    let Some(cual) = cual else { return fila };
    let fila = if s.hojeo.se_ve_la_fila(&cual, donde) {
        fila.on_layout(|s: &mut State, marco: [f32; 4]| s.hojeo.colocar(marco))
    } else {
        fila
    };
    al_senalar(fila, cual, donde, true)
}

fn al_senalar(pieza: El, cual: Cual, donde: &'static str, en_fila: bool) -> El {
    pieza
        .on_hover_change(move |s: &mut State, dentro: bool, tx: &mut Tx| {
            hojear::senalar(s, &cual, (donde, en_fila), dentro, tx);
        })
        .on_pointer_move_local(move |s: &mut State, p: rune::PointerEvent, tx: &mut Tx| {
            hojear::mover(s, donde, p.x / p.w.max(1.0), tx);
        })
}

/// La hoja de la fila que se señala.
pub(super) fn capa(s: &State, l: &Lienzo) -> Option<El> {
    /// Lo que la separa de su fila, y su marco.
    const AIRE: f32 = 6.0;
    const MARCO: f32 = 6.0;
    let (hoja, [x, y, _, de_la_fila]) = s.hojeo.de_una_fila()?;
    let lv = &l.en_vidrio();
    let [ancho, alto] = HOJA;
    // Debajo de su fila; si ahí no cabe, encima.
    let entera = alto + MARCO * 2.0;
    let debajo = y + de_la_fila + AIRE;
    let arriba = if debajo + entera > l.alto - AIRE {
        (y - AIRE - entera).max(AIRE)
    } else {
        debajo
    };
    let izquierda = x.min(l.ancho - ancho - MARCO * 2.0 - AIRE).max(AIRE);
    let dentro = el()
        .w(ancho)
        .h(alto)
        .radius(l.tk.r_ctl)
        .clip_rounded(l.tk.r_ctl)
        .fill(Color::BLACK)
        .child(momentos(s, l, &hoja, l.tk.r_ctl));
    Some(
        de_vidrio(lv, l.tk.r_card, col().padding(MARCO).child(dentro))
            .key("hoja-de-momentos")
            .inert()
            .a11y_hidden()
            .absolute(izquierda, arriba)
            .transition(Transition::opacity())
            .transition_motion(
                Curve::tween(0.16, Easing::EASE_OUT),
                Curve::tween(0.10, Easing::EASE_IN),
            ),
    )
}

/// El de ahora fundiéndose sobre el de antes, y por dónde va.
fn momentos(s: &State, l: &Lienzo, h: &Hoja<'_>, radio: f32) -> El {
    let uno = |(i, puntos): (usize, &rune::Pixels)| {
        el().key(format!("momento-{i}"))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .pixels_fit(puntos, SurfaceFit::Fill)
            .transition(Transition::opacity())
            // El de antes sigue entero debajo hasta que lo tapa: a medias se vería la portada por detrás.
            .transition_motion(Curve::tween(FUNDIDO, Easing::EASE_IN_OUT), Anim::INSTANT)
    };
    el().key("momentos")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .radius(radio)
        .clip_rounded(radio)
        .inert()
        .a11y_hidden()
        .children(h.antes.map(uno))
        .child(uno(h.ahora))
        .child(
            el().key("por-donde-va")
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(RAYA)
                .fill(Color::BLACK.alpha(0.42))
                .child(
                    el().absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .origin(0.0, 0.5)
                        .fill(l.tk.accent)
                        .live_w_frac(&s.hojeo.raya),
                ),
        )
}
