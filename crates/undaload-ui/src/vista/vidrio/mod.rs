//! Vidrio líquido para lo que flota: buscador, menús, diálogos, avisos, muelle y controles.
//!
//! La vista solo dice «esto es de vidrio» con [`de_vidrio`]; lo pinta [`Pintor`] al dibujar cada
//! fotograma, porque necesita leer lo que ya hay debajo. Reglas, en `docs/diseno.md` §3: solo en lo que
//! flota, nunca en listas ni donde se lee, y nunca un vidrio sobre otro.

mod material;
mod pintor;
#[cfg(test)]
mod pruebas;
mod video;

use rune::{Color, Effect, El, Shadow, Spring, SpringPair, Transition, Tx, Vec2};
use rune_kit::{Kit, PopupBackdrop};

#[cfg(test)]
pub(crate) use material::CUBRE;
use material::ENTRA;
pub use material::Vidrio;
pub use pintor::Pintor;
pub(crate) use video::con_video;

use super::Lienzo;

/// Marca con que se reconocen las piezas de vidrio entre los huecos de Rune.
const MARCA: u32 = 0x5649_4452;

/// Cómo se llaman en las herramientas de Rune.
pub(crate) const NOMBRE: &str = "vidrio";

/// Hace de vidrio una pieza de esquinas `radio`. Con «Reducir transparencia» o «Aumentar
/// contraste» queda opaca y con borde.
pub(crate) fn de_vidrio(l: &Lienzo, radio: f32, pieza: El) -> El {
    let pieza = pieza
        .radius(radio)
        .continuous_corners()
        // Con esto las pruebas de movimiento saben que lo de debajo no se lee.
        .trace_name(NOMBRE);
    if !l.tk.translucido() {
        return con_sombra(l.tk.dark, pieza)
            .fill(l.tk.cara())
            .border(1.0, l.tk.line[2])
            // Una cara opaca a medio fundir deja leer dos cosas a la vez: está o no está.
            .transition(Transition::none());
    }
    con_sombra(l.tk.dark, pieza)
        .effect(MARCA)
        .effect_backdrop(true)
        .effect_backdrop_bounded(true)
        .effect_bleed(material::ALREDEDOR)
        .effect_applies_opacity(true)
        .effect_data(escribir(&l.tk.liquido()))
        .effect_fallback(l.tk.cara())
        // Bajo un vidrio la sombra se vería a través: solo cae por fuera.
        .shadow_outside()
        .transition(aparecer())
}

/// De dónde crece lo que se despliega: del borde que toca a su botón.
pub(crate) const HACIA_ABAJO: Vec2 = Vec2 { x: 0.5, y: 0.0 };
pub(crate) const HACIA_ARRIBA: Vec2 = Vec2 { x: 0.5, y: 1.0 };

/// El teclado entra en la lista `clave` que se acaba de abrir; al cerrarse, rune-kit lo devuelve a su botón. Lo hace
/// él solo con las que son modales, y las que dejan a la vista otros controles no lo son.
pub(crate) fn entrar_en_la_lista(tx: &mut Tx, clave: &str) {
    let con_teclas = tx.by_keys();
    tx.focus_when_shown(format!("{clave}-menu"), con_teclas);
}

/// Hace de vidrio la lista que `montar` despliega con rune-kit, si está abierta.
pub(crate) fn desplegar<R>(
    l: &Lienzo,
    capas: &mut Vec<El>,
    desde: Vec2,
    montar: impl FnOnce(&Kit, &mut Vec<El>) -> R,
) -> R {
    let l = l.en_vidrio();
    let mut k = Kit::clone(&l.k);
    // La cara y la sombra las pone el vidrio.
    k.elevation.floating.clear();
    k.metrics.popup_backdrop = Some(PopupBackdrop::tinted(0.0, Color::TRANSPARENT));
    let mut propias = Vec::new();
    let sale = montar(&k, &mut propias);
    // rune-kit apila primero lo que cierra al pulsar fuera y encima la lista.
    if let Some(lista) = propias.pop() {
        capas.extend(propias);
        let lista = de_vidrio(&l, LISTA, lista);
        capas.push(if l.tk.translucido() {
            lista.transition(aparecer_desde(desde))
        } else {
            lista
        });
    }
    sale
}

/// Radio de una lista desplegada.
const LISTA: f32 = 12.0;

/// Cómo llega y se va una pieza. Entra ya esmerilada (véase [`ENTRA`]) y crece hasta su sitio
/// mientras toma cuerpo; al irse se deshace sin moverse.
pub(crate) fn aparecer() -> Transition {
    aparecer_desde(Vec2 { x: 0.5, y: 0.5 })
}

fn aparecer_desde(anchor: Vec2) -> Transition {
    Transition {
        insertion: Effect {
            opacity: ENTRA,
            scale: 0.97,
            anchor,
            ..Effect::IDENTITY
        },
        removal: Effect::opacity(0.0),
        springs: SpringPair {
            enter: Spring::new(0.34, 0.0),
            exit: Spring::new(0.18, 0.0),
        },
        ..Transition::opacity()
    }
}

/// Un filo oscuro de medio punto y tres sombras, de la más pegada a la más larga.
pub(crate) fn con_sombra(oscuro: bool, pieza: El) -> El {
    let sombra = |y: f32, blur: f32, spread: f32, claro: f32, noche: f32| Shadow {
        y,
        blur,
        spread,
        color: Color {
            a: if oscuro { noche } else { claro },
            ..Color::BLACK
        },
        ..Shadow::default()
    };
    [
        sombra(0.0, 0.0, 0.5, 0.15, 0.55),
        sombra(1.0, 3.0, 0.0, 0.03, 0.34),
        sombra(5.0, 14.0, 0.0, 0.05, 0.30),
        sombra(18.0, 44.0, -8.0, 0.16, 0.50),
    ]
    .into_iter()
    .fold(pieza, El::box_shadow)
}

/// Los datos de una pieza viajan en los cuatro números que Rune guarda con ella.
fn escribir(v: &Vidrio) -> [f32; 4] {
    let byte = |x: f32| u32::from((x.clamp(0.0, 1.0) * 255.0).round() as u8);
    let [r, g, b] = v.tinte.map(byte);
    let medio = |x: f32| u32::from((x.clamp(0.0, 1.0) * 65535.0).round() as u16);
    [
        v.escarcha,
        f32::from_bits(
            r | g << 8 | b << 16 | u32::from(v.oscuro) << 24 | (byte(v.cuerpo) >> 1) << 25,
        ),
        f32::from_bits(medio(v.lectura[0]) | medio(v.lectura[1]) << 16),
        f32::from_bits(medio(v.escritorio[0]) | medio(v.escritorio[1]) << 16),
    ]
}

fn leer(datos: [f32; 4]) -> Vidrio {
    let tinte = datos[1].to_bits();
    let byte = |n: u32| (tinte >> n & 0xff) as f32 / 255.0;
    let par = |x: f32| {
        let n = x.to_bits();
        [(n & 0xffff) as f32 / 65535.0, (n >> 16) as f32 / 65535.0]
    };
    Vidrio {
        escarcha: datos[0],
        cuerpo: (tinte >> 25) as f32 / 127.0,
        oscuro: tinte >> 24 & 1 == 1,
        tinte: [byte(0), byte(8), byte(16)],
        lectura: par(datos[2]),
        escritorio: par(datos[3]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_datos_llegan_enteros_al_pintor() {
        for oscuro in [true, false] {
            let v = Vidrio {
                escarcha: 0.42,
                cuerpo: 0.7,
                oscuro,
                tinte: [0.0, 0.5, 1.0],
                lectura: [0.085, 1.0],
                escritorio: [0.46, 0.0],
            };
            let w = leer(escribir(&v));
            assert_eq!((w.escarcha, w.oscuro), (v.escarcha, v.oscuro));
            for (a, b) in [
                (w.cuerpo, v.cuerpo),
                (w.tinte[1], v.tinte[1]),
                (w.lectura[0], v.lectura[0]),
                (w.escritorio[0], v.escritorio[0]),
            ] {
                assert!((a - b).abs() < 0.008, "{a} {b}");
            }
        }
    }
}
