//! Lo que tiene delante la persona, y no lo que cambia por dentro. También lo usan las pruebas de fuera de la app, así
//! que no puede pedir nada de ella.

use std::fmt::Write as _;

/// Los que ocupan la ventana entera: lo que haya detrás no se ve, aunque siga puesto.
const TAPAN: [&str; 2] = ["visor", "reproductor"];

/// Cada pieza que asoma, con lo que dice, su sitio y su color. Si al pulsar algo esto no cambia, para quien mira no ha
/// pasado nada.
pub fn lo_que_se_ve<S: 'static>(rt: &rune::Runtime<S>) -> String {
    let piezas = rt.elements();
    let tapa = piezas
        .iter()
        .rposition(|e| !e.exiting && e.key.as_deref().is_some_and(|k| TAPAN.contains(&k)));
    let mut visto = String::new();
    for e in piezas.iter().skip(tapa.unwrap_or(0)) {
        let [x, y, ancho, alto] = e.visible.map(f32::round);
        if e.exiting || e.opacity <= 0.02 || ancho < 1.0 || alto < 1.0 {
            continue;
        }
        let dice = e.text.as_deref().or(e.label.as_deref()).unwrap_or_default();
        let foco = e.focused && e.focus_visible;
        if dice.is_empty() && e.effective_fill.is_none() && !foco {
            continue;
        }
        let _ = writeln!(
            visto,
            "{x} {y} {ancho} {alto} {dice} {:?} {:?} {:?} {foco}",
            e.effective_fill, e.text_color, e.border_color
        );
    }
    visto
}
