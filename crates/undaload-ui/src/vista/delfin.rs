//! El delfín, dibujado dentro de la marea: mientras salta, el agua se pinta con un sombreador que es el de
//! siempre con él en medio de sus olas. El de siempre no se toca, y sin delfín es el único que hay.

use std::sync::LazyLock;

use rune::{Cx, El, ElementShader, Pixels, ShaderSpec, el};

use super::tinta::Ajustes;
use super::{Mar, marea::OLEAJE};
use crate::delfin::{Delfin, Salto, Sitio, Vivo};
use crate::state::State;

/// Lo que sube el salto por encima del agua. Treinta y dos puntos de la rejilla, cuatro veces la matriz de
/// Bayer: así los de arriba siguen el dibujo de los de abajo.
pub(super) const CIELO: f32 = 112.0;

/// Dónde se mete en `marea.wgsl`: lo que hay, y lo que queda.
const PUNTADAS: [(&str, &str); 4] = [
    (
        "let q = (celda + 0.5) * lado * lejos;",
        "let q = (celda + 0.5) * lado * lejos - vec2<f32>(0.0, u_rune.params[6].y);",
    ),
    (
        "let f = f32(i);",
        "let f = f32(i);\n        if (f == u_rune.params[6].z) {\n            let hay = salta(q, \
         vec3<f32>(densidad, espuma, capa), f);\n            densidad = hay.x;\n            espuma = hay.y;\n            \
         capa = hay.z;\n        }",
    ),
    ("- ola.x - anillo)", "- ola.x - anillo - empuje(q.x, i))"),
    (
        "    // El punto no se enciende de golpe",
        "    if (u_rune.params[6].z > 3.5) {\n        let hay = salta_delante(q, vec3<f32>(densidad, espuma, \
         capa), t, bravura);\n        densidad = hay.x;\n        espuma = hay.y;\n        capa = hay.z;\n    \
         }\n    // Por encima del agua solo está él: ahí la marea no deja ni un punto suelto.\n    \
         if (q.y < 0.0 && densidad < 0.02) {\n        return vec4<f32>(0.0);\n    }\n    // El punto no se enciende de golpe",
    ),
];

pub(crate) static DELFIN: LazyLock<ShaderSpec> = LazyLock::new(|| {
    let marea = PUNTADAS
        .iter()
        .fold(include_str!("marea.wgsl").to_owned(), |marea, (de, a)| {
            marea.replace(de, a)
        });
    ShaderSpec::new(marea + include_str!("delfin.wgsl"))
});

/// Su silueta, como distancias. La dibuja `scripts/delfin.py`.
static MAPA: LazyLock<Pixels> = LazyLock::new(|| {
    let mapa = rune::image::png_rgba8(include_bytes!("../../../../assets/delfin-mapa.png"))
        .expect("el mapa es un PNG");
    let (ancho, alto) = mapa.dimensions();
    Pixels::from_rgba(ancho, alto, mapa.into_raw())
});

/// El agua con él. `ajustes` son los de la marea y `cielo`, lo que esta pieza sube por encima de ella.
pub(super) fn con_el(ajustes: Ajustes, salto: &Salto, vivo: &Vivo, cielo: f32) -> ElementShader {
    ElementShader::new(&*DELFIN)
        .texture(&MAPA)
        .uniforms(
            ajustes
                .vec4([0.0, cielo, salto.ola as f32, salto.largo])
                .live_vec4(&vivo.cuerpo)
                .live_vec4(&vivo.gesto)
                .live_vec4(&vivo.salida)
                .live_vec4(&vivo.entrada)
                .de_rune(),
        )
        .hide_while_compiling()
}

/// Lo que se le ve por encima del agua, justo encima de ella.
pub(super) fn cielo(ajustes: Ajustes, salto: &Salto, vivo: &Vivo) -> El {
    el().key("cielo-del-delfin")
        .w_full()
        .h(CIELO)
        .shader(con_el(ajustes, salto, vivo, CIELO))
}

/// Apunta dónde podría saltar: el agua del panel, y el buscador si está delante.
pub(super) fn mirar_el_sitio(s: &State, cx: &Cx<State>) {
    let delfin: &Delfin = &s.delfin;
    // Sin ventana, en capturas y pruebas, se compila al dibujarlo.
    delfin
        .listo
        .set(!crate::sistema::con_ventana() || cx.is_shader_ready(&DELFIN));
    let mar = s.oceano.puesta.get();
    let portada = super::buscar::en_portada(s);
    // Con algo que continuar, el agua de la portada baja, y a los lados de la tira sigue habiendo cielo.
    let en_calma = (mar == Mar::Calma || mar == Mar::Remanso && portada) && !super::tapada(s);
    let panel = en_calma
        .then(|| cx.window_layout_with("panel-vivo", |r| r))
        .flatten();
    delfin.sitio.set(panel.map(|[x, y, ancho, alto]| {
        let agua = y + alto - mar.nivel();
        let estorbo = portada
            .then(|| cx.window_layout_with("buscador-portada", |r| r))
            .flatten()
            .map(|[bx, by, bw, bh]| [bx - x, bx + bw - x, by + bh - agua]);
        Sitio {
            ancho,
            baja: mar == Mar::Remanso,
            estorbo,
        }
    }));
}

/// Lo que mide el agua entera, con su cielo: por encima no se dibuja nada.
const _: () = assert!(CIELO + OLEAJE < 500.0);

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_cose_a_la_marea_en_su_sitio_y_una_sola_vez() {
        let marea = include_str!("marea.wgsl");
        for (de, _) in PUNTADAS {
            assert_eq!(marea.matches(de).count(), 1, "«{de}»");
        }
    }

    #[test]
    fn el_cielo_no_descoloca_los_puntos() {
        let celdas = CIELO / super::super::marea::PUNTO;
        assert_eq!(celdas % 8.0, 0.0);
    }
}
