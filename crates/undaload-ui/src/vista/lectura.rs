//! Un libro en su propia ventana: el mismo lector que en la de la app, con todo lo suyo.

use rune::{Cx, El, col};

use super::Lienzo;
use crate::state::State;
use crate::visor::otras;

pub fn ver(s: &State, cx: &mut Cx<State>) -> El {
    let l = Lienzo::de_lectura(s, cx);
    let fondo = col().w_full().h_full().fill(l.tk.bg[1]);
    let Some(ventana) = cx.window_key().and_then(|c| otras::de_clave(s, c)) else {
        return fondo;
    };
    super::piezas::foco_y_ayudas(cx, &l.k, &l.tk);
    let suyo = otras::el_de(s, &ventana);
    suyo.entero.set(cx.is_full_screen());
    // Coloca lo suyo según la ventana, y eso lo hace la siguiente vuelta.
    if suyo.cambia_de_tamano([l.ancho, l.alto]) {
        cx.wake_at_wall_time(std::time::SystemTime::now());
    }
    let botones = cx.titlebar_inset();
    let capa = otras::pintando(s, &ventana, || super::visor::capa(s, &l, botones));
    fondo
        .key("lectura-aparte")
        .children(capa.map(|(sala, _)| sala))
}
