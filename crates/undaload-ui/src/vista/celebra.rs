//! La celebración, dibujada: los mismos puntos en dos capas, una dentro del panel y otra detrás de lo demás de la
//! ventana. Van por debajo de todo lo que se lee, y a través del cristal del buscador se ven borrosos.

use std::sync::LazyLock;

use rune::{Cx, El, ShaderSpec, el};

use super::Lienzo;
use super::marea::tintas;
use super::tinta::{Ajustes, con_tinta};
use crate::celebra::{PUNTO, Sitios};
use crate::state::State;

pub(super) static CELEBRA: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("celebra.wgsl")));

/// Apunta dónde está cada cosa: de ahí salen los cohetes, ahí da la lluvia y ahí cabe el número.
pub(super) fn medir(s: &State, l: &Lienzo, cx: &Cx<State>) {
    /// Las crestas se quedan por debajo del nivel del agua.
    const CRESTA: f32 = 0.74;
    let caja = |clave: &str| cx.window_layout_with(clave, |r| r);
    let panel = caja("panel-vivo");
    let pie = panel.map_or(l.alto, |[_, y, _, h]| y + h);
    s.celebra.sitios.set(Sitios {
        ventana: [l.ancho, l.alto],
        panel,
        cristal: caja("caja-portada"),
        ella: caja("undine-de-fiesta"),
        letrero: caja("que-buscas"),
        mar: pie - CRESTA * super::mar(s).map_or(0.0, super::Mar::nivel),
    });
}

fn capa(s: &State, l: &Lienzo, clave: &'static str, en: [f32; 2], aparte: [f32; 4]) -> El {
    let ajustes = tintas(
        &l.tk.puntos,
        Ajustes::new()
            .f32(PUNTO)
            .f32(en[0])
            .f32(en[1])
            .live_f32(&s.celebra.ve),
    )
    .vec4(aparte)
    .vec4(s.celebra.sitios.get().letrero.unwrap_or_default());
    let pieza = el()
        .key(clave)
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert()
        .a11y_hidden();
    con_tinta(pieza, &CELEBRA, ajustes, Some(&s.celebra.puntos))
}

/// Dentro del panel, encima del mar y debajo de lo demás.
pub(super) fn en_el_panel(s: &State, l: &Lienzo) -> Option<El> {
    let [x, y, ..] = s.celebra.sitios.get().panel?;
    s.celebra
        .se_ve()
        .then(|| capa(s, l, "celebra", [x, y], [0.0; 4]))
}

/// Detrás del lateral y de la barra de arriba. Lo que tapa el panel lo pinta la otra.
pub(super) fn detras(s: &State, l: &Lienzo) -> Option<El> {
    let panel = s.celebra.sitios.get().panel?;
    s.celebra
        .se_ve()
        .then(|| capa(s, l, "celebra-detras", [0.0; 2], panel))
}
