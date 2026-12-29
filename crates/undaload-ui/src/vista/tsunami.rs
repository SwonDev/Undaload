//! El tsunami, dibujado: la capa de agua que cruza la ventana, y lo que hace con cada fila que se lleva.

use std::sync::LazyLock;

use rune::{Anim, Color, Curve, Cx, Easing, El, ElementShader, ShaderSpec, Transition, el};

use super::Lienzo;
use super::marea::tintas;
use super::tinta::Ajustes;
use crate::state::{Pantalla, State};
use crate::tsunami::{Arrastre, Cajas, PUNTO, de_descargas, de_la_biblioteca};

static TSUNAMI: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("tsunami.wgsl")));
static DESHACE: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("deshace.wgsl")));

/// Los suyos: se compilan al abrir, para que la primera ola no llegue sin agua.
pub(crate) fn sombreadores() -> [&'static ShaderSpec; 2] {
    [&TSUNAMI, &DESHACE]
}

/// Cuánto vela la ola lo que tiene debajo: entre los puntos se sigue leyendo dónde se está.
const VELO: f32 = 0.50;

/// Apunta dónde están las listas y lo que se va a llevar, antes de montarlas.
pub(super) fn medir(s: &State, l: &Lienzo, cx: &Cx<State>) {
    let caja = |clave: &str| cx.window_layout_with(clave, |r| r);
    let lista = ["biblioteca-lista", "archivos-columna", "lista-descargas"]
        .into_iter()
        .find_map(|clave| caja(clave).map(|[x, ..]| x));
    let mut cajas = Cajas::new();
    let mut fila = None;
    if s.tsunami.hay_algo() {
        if s.pantalla == Pantalla::Descargas {
            buscar(super::descargas::en_orden(s), |r| {
                let suya = caja(&r.clave)?;
                if r.ids.iter().all(|id| s.tsunami.es_suya(id)) {
                    cajas.extend(r.ids.iter().map(|id| (de_descargas(id), suya)));
                    cajas.insert(r.clave, suya);
                }
                Some(())
            });
        } else {
            let ids = s.biblioteca.entradas.iter().flat_map(|e| &e.ids);
            buscar(ids, |id| {
                // En una serie o en Espacio van dentro de otras cosas, con otro nombre.
                let suya = caja(&format!("candidata-{id}")).or_else(|| caja(&format!("e:{id}")))?;
                if s.tsunami.es_suyo(*id) {
                    fila = fila.or(Some(suya[0]));
                    cajas.insert(de_la_biblioteca(*id), suya);
                }
                Some(())
            });
        }
    }
    // Sin ventana, en capturas y pruebas, se compilan al dibujarlos.
    let listo =
        !crate::sistema::con_ventana() || sombreadores().iter().all(|w| cx.is_shader_ready(w));
    s.tsunami.medir(
        [l.ancho, l.alto],
        (lista.unwrap_or(0.0), fila),
        cajas,
        listo,
    );
}

/// Recorre una lista hasta pasar lo que se ve: `ver` dice si eso está puesto. Una de diez mil no se mira entera.
fn buscar<T>(lista: impl IntoIterator<Item = T>, mut ver: impl FnMut(T) -> Option<()>) {
    const SIN_VER: usize = 48;
    let mut seguidas = None;
    for cosa in lista {
        match (ver(cosa), &mut seguidas) {
            (Some(()), _) => seguidas = Some(0),
            (None, Some(n)) if *n >= SIN_VER => return,
            (None, Some(n)) => *n += 1,
            (None, None) => {}
        }
    }
}

/// El agua, encima de todo y sin estorbar a nada.
pub(super) fn capa(s: &State, l: &Lienzo) -> Option<El> {
    let (agua, medida) = s.tsunami.agua(s.pantalla)?;
    let ajustes = tintas(
        &l.tk.puntos,
        // Sobre claro, la espuma no puede ser blanca: es la tinta entera.
        Ajustes::new().vec4([PUNTO, if l.tk.dark { 0.42 } else { 0.0 }, VELO, 0.0]),
    )
    .color(Color {
        a: 1.0,
        ..l.tk.panel()
    })
    .color(l.tk.tinta[0])
    .live_vec2(medida);
    Some(
        el().key("tsunami")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .inert()
            .a11y_hidden()
            .shader(
                ElementShader::new(&*TSUNAMI)
                    .texture(agua)
                    .uniforms(ajustes.de_rune())
                    .hide_while_compiling(),
            ),
    )
}

/// Lo que tarda lo que queda en ocupar los huecos, detrás de la ola.
const RECOLOCARSE: f32 = 0.28;

/// Mientras hay ola, lo que cambia por otra cosa, como un disco del que solo queda una canción, se va de una vez, y
/// lo nuevo entra cuando las demás ya han pasado: no se leen dos cosas en el mismo sitio.
fn por_turno(pieza: El) -> El {
    pieza
        .transition(Transition::opacity())
        .transition_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.001, Easing::Linear),
        )
        .enter_delay(RECOLOCARSE)
}

/// Una portada de la rejilla, en el puesto `i` de los que van de `por_fila` en `por_fila`. Si acaba de cambiar de
/// puesto, un fotograma donde estaba, y de ahí a su sitio.
pub(super) fn desde_donde_estaba(
    s: &State,
    pieza: El,
    clave: &str,
    i: usize,
    por_fila: usize,
    [ancho, alto]: [f32; 2],
) -> El {
    if !s.tsunami.hay_ola(s.pantalla) {
        return pieza;
    }
    let pieza = por_turno(pieza);
    let Some(estaba) = s.tsunami.puesto_de_antes(clave, i) else {
        return pieza
            .offset(0.0, 0.0)
            .offset_motion(Curve::tween(RECOLOCARSE, Easing::EASE_OUT));
    };
    let columna = |n: usize| (n % por_fila) as f32;
    let fila = |n: usize| (n / por_fila) as f32;
    pieza
        .offset(
            (columna(estaba) - columna(i)) * ancho,
            // Las que vienen de muy abajo salen del borde: no cruzan la pantalla entera.
            (fila(estaba) - fila(i)).clamp(-3.0, 3.0) * alto,
        )
        .offset_motion(Anim::INSTANT)
}

/// Una pieza de una lista, que empieza a `x` puntos de su borde, o donde se la vea; `esquina`, dónde está en la ventana,
/// si se sabe. Si la ola se la lleva, se deshace por donde la toca el agua, y ya no se puede pulsar: está borrada. Si se
/// queda y nadie la mueve ya (`desliza`), va hasta su sitio.
pub(super) fn arrastrar(
    s: &State,
    l: &Lienzo,
    pieza: El,
    suya: Option<Arrastre<'_>>,
    x: Option<f32>,
    esquina: Option<[f32; 2]>,
    desliza: bool,
) -> El {
    let Some(suya) = suya else {
        if !desliza || !s.tsunami.hay_ola(s.pantalla) {
            return pieza;
        }
        // Una lista larga coloca sus filas de golpe. Si a la vez pierden un desplazamiento, aunque no sea nada,
        // van hasta su sitio desde donde se las veía.
        let nada = if s.tsunami.por_recolocar() {
            0.001
        } else {
            0.0
        };
        return por_turno(pieza)
            .offset(0.0, nada)
            .offset_motion(Curve::tween(RECOLOCARSE, Easing::EASE_OUT));
    };
    // Sin saber dónde está, se va con la cresta.
    let esquina = esquina.filter(|_| suya.mojado.is_some());
    let [x, y] = esquina.unwrap_or_else(|| [s.tsunami.empieza(x), 0.0]);
    let ajustes = tintas(
        &l.tk.puntos,
        Ajustes::new().vec4([PUNTO, x, l.ancho, crate::tsunami::DESHACERSE]),
    )
    .live_vec2(suya.paso)
    .vec2([y, f32::from(esquina.is_some())]);
    let mut dibujo = ElementShader::new(&*DESHACE).uniforms(ajustes.de_rune());
    if let Some(mojado) = suya.mojado {
        dibujo = dibujo.texture(mojado);
    }
    pieza.inert().a11y_hidden().shader(dibujo)
}
