//! El escenario de todos los visores: lo suyo en medio, arriba con qué salir y qué es, y abajo la cápsula
//! con lo que lo mueve. Los controles se apartan solos, como en el reproductor.

use crate::idioma::text;
use rune::{
    Align, Color, Curve, Easing, El, Icon, PointerPress, ScrollSpec, Transition, Tx, col, el, row,
};
use rune_kit::{ControlSize, IconButton, IconButtonVariant};

use super::marea::{Mar, bajo_el_mensaje, la_que_cabe, marea, olita};
use super::piezas::{VIDRIO, cristal};
use super::trama::{Agua, tramado};
use super::vidrio::de_vidrio;
use super::{CABECERA, Lienzo};
use crate::icons;
use crate::menus::{self, Sobre};
use crate::state::State;
use crate::visor::{self, Partes, otras};
use crate::vista::piezas::Dice as _;

/// Lo que tarda en taparse lo de debajo, como en el reproductor.
const FONDO: f32 = 0.12;
/// Ancho máximo de la cápsula.
const CAPSULA: f32 = 780.0;
/// Alto de las de la cabecera.
const EN_VIDRIO: f32 = 44.0;
/// Hasta dónde llega de día la sombra de la cabecera.
const VELO: f32 = CABECERA + 12.0;

/// La capa del visor abierto, si hay alguno. Lo que se despliega encima va a `capas`. La acompaña el
/// color de su fondo.
pub fn capa(s: &State, l: &Lienzo, margen_botones: f32) -> Option<(El, Color)> {
    let a = otras::este(s).abierto.as_deref()?;
    let ventana = otras::ventana_de(s);
    let noche = a.visor.de_noche();
    let papel = a.visor.papel(s);
    let l = &match papel {
        Some(papel) => l.con_luz(s, visor::documento::es_oscuro(papel)),
        None if noche => l.de_noche(s),
        None => l.clone(),
    };
    let Partes {
        escenario,
        detalle,
        acciones,
        capsula,
        abraza,
        capas: suyas,
        fijos,
    } = a.visor.pintar(s, l, &a.pase);
    a.fijos.set(fijos);
    let visible = if a.controles || fijos { 1.0 } else { 0.0 };
    // Casi negro: la foto o la viñeta mandan.
    let fondo = if noche {
        Color::srgb_u8(7, 10, 12)
    } else {
        papel.unwrap_or(l.tk.bg[1])
    };
    let negro = |a| Color { a, ..Color::BLACK };
    let esta = ventana.clone();
    let mut sala = col()
        .key("visor")
        .role("dialog")
        .label(crate::idioma::dicho(tf!("Visor: {}", a.pase.titulo)))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(fondo)
        .transition(Transition::opacity())
        .transition_motion(
            Curve::tween(FONDO, Easing::EASE_OUT),
            Curve::tween(super::SALIR, Easing::EASE_IN),
        )
        .modal_tx(false, visor::escapar)
        .on_pointer_move_local(move |s: &mut State, _, tx: &mut Tx| {
            otras::tocar(s, &esta);
            if let Some(a) = &otras::el_de(s, &esta).abierto {
                a.movido.set(true);
                if a.controles {
                    tx.live_only();
                } else {
                    tx.request_poll();
                }
            }
        })
        .child(
            el().key("escenario")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .on_secondary_press(al_pulsar(ventana))
                .child(menus::con_su_texto(el().w_full().h_full().child(escenario))),
        )
        // Lo que pase por debajo de la cabecera se lee mal: la sombra lo aparta.
        .child(
            col()
                .key("sombra-visor")
                .absolute(0.0, 0.0)
                .w_full()
                .h(if noche { 110.0 } else { VELO })
                .inert()
                .opacity(visible)
                .children(if noche {
                    // Sobre una página en blanco también se tiene que leer: entera hasta donde hay letras.
                    let paradas = [(0.0, 0.82), (0.45, 0.72), (0.72, 0.36), (1.0, 0.0)];
                    vec![apagado(paradas.map(|(donde, a)| (donde, negro(a))))]
                } else {
                    // Un renglón que pasara por detrás de los suyos se montaría con ellos.
                    vec![
                        el().key("tapa-visor")
                            .w_full()
                            .h(hasta_las_letras(l))
                            .fill(fondo),
                        apagado([(0.0, fondo), (1.0, Color { a: 0.0, ..fondo })]),
                    ]
                }),
        )
        .child(
            cabecera(l, &a.pase.titulo, detalle, acciones, margen_botones, noche).opacity(visible),
        );
    if let Some(capsula) = capsula {
        let vidrio = &l.en_vidrio();
        let ancho = (l.ancho - if l.compacto { 20.0 } else { 40.0 }).min(CAPSULA);
        sala = sala.child(
            row()
                .key("pie-visor")
                .pin(
                    Some(0.0),
                    None,
                    Some(0.0),
                    Some(if l.compacto { 10.0 } else { 20.0 }),
                )
                .justify_center()
                .child(
                    cristal(
                        vidrio,
                        if abraza {
                            col().max_w(ancho)
                        } else {
                            col().w(ancho)
                        }
                        .px(14.0)
                        .py(10.0)
                        .child(capsula),
                    )
                    .opacity(visible),
                ),
        );
    }
    // Dentro del visor, que es un diálogo: fuera de él, ni el teclado ni VoiceOver llegarían.
    Some((sala.children(suyas), fondo))
}

/// Su menú. En otra ventana lo contesta ella, y no la de la app.
fn al_pulsar(ventana: otras::Ventana) -> impl Fn(&mut State, PointerPress, &mut Tx) + 'static {
    let en_la_app = menus::al_pulsar(Sobre::Visor);
    move |s, donde, tx| {
        if ventana.is_none() {
            return en_la_app(s, donde, tx);
        }
        let hoja = otras::con(s, &ventana, |s| menus::hoja(s, &Sobre::Visor));
        let suya = ventana.clone();
        menus::abrir_hoja(s, hoja, (donde.x, donde.y), tx, move |s, orden, tx| {
            otras::con(s, &suya, |s| menus::hacer(s, &Sobre::Visor, orden, tx));
        });
    }
}

/// El alto de la cápsula de la cabecera: sus dos renglones crecen con la letra, y dentro tienen que caber enteros.
fn en_vidrio_mide(l: &Lienzo) -> f32 {
    /// Lo que no es letra.
    const AIRE: f32 = 8.0;
    (l.k.text_size(EN_VIDRIO - AIRE) + AIRE).min(CABECERA + 8.0)
}

/// Lo que queda de la sombra, apagándose hacia abajo.
fn apagado<const N: usize>(paradas: [(f32, Color); N]) -> El {
    el().w_full()
        .grow(1.0)
        .linear_gradient(std::f32::consts::PI, paradas)
}

/// Dónde acaba el segundo renglón de la cabecera, que va centrado en ella.
fn hasta_las_letras(l: &Lienzo) -> f32 {
    /// Lo que miden los dos renglones con el aire de cada uno.
    const RENGLONES: f32 = 42.0;
    (CABECERA + 8.0)
        .midpoint(l.k.text_size(RENGLONES))
        .min(VELO - 4.0)
}

fn cabecera(
    l: &Lienzo,
    titulo: &str,
    detalle: Option<String>,
    acciones: Vec<El>,
    margen_botones: f32,
    en_vidrio: bool,
) -> El {
    let textos = col();
    // Sobre la barra ocupan lo que sobra; en su cápsula, lo que miden.
    let textos = if en_vidrio {
        textos.shrink()
    } else {
        textos.grow(1.0)
    };
    let mut textos = textos.min_w(0.0).gap(1.0).child(
        text(titulo.to_owned())
            .role("heading")
            .font(l.k.ty.ui_medium)
            .color(l.tk.tinta[0])
            // Muchos archivos seguidos solo se distinguen por su número, que va al final.
            .truncate_middle(),
    );
    textos = textos.children(detalle.map(|d| {
        text(d)
            .key("detalle-visor")
            .font(l.k.ty.text_small)
            .font_features([(*b"tnum", 1)])
            .color(l.tk.tinta[1])
            .truncate()
    }));
    let volver = IconButton::new(&icons::VOLVER)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .dice(t!("Cerrar el visor (Esc)"))
        .on_press(|s: &mut State, tx: &mut Tx| visor::salir(s, tx))
        .build(&l.k)
        .key("cerrar-visor");
    let dentro = if en_vidrio {
        // Por debajo pasa la página: una raya de la viñeta tachaba el título.
        let capsula = |caja: El| {
            de_vidrio(
                &l.en_vidrio(),
                VIDRIO,
                caja.h(en_vidrio_mide(l)).gap(4.0).items_center(),
            )
        };
        let mut hay = vec![
            // En una ventana estrecha se corta el título, y no los botones de la otra.
            capsula(row().pl(4.0).pr(16.0).min_w(0.0).shrink())
                .child(volver)
                .child(textos),
            el().grow(1.0),
        ];
        if !acciones.is_empty() {
            hay.push(capsula(row().px(6.0)).children(acciones));
        }
        hay
    } else {
        [volver, textos].into_iter().chain(acciones).collect()
    };
    row()
        .key("cabecera-visor")
        .absolute(0.0, 0.0)
        .w_full()
        // La misma altura que la barra de la app: ahí quedan los botones de la ventana.
        .h(CABECERA + 8.0)
        .pl(if margen_botones > 0.0 { 92.0 } else { 12.0 })
        .pr(14.0)
        .gap(10.0)
        .items_center()
        .transition(Transition::opacity())
        .transition_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.06, Easing::EASE_IN),
        )
        .enter_delay(FONDO)
        .window_drag()
        .children(dentro)
}

/// Mientras llega lo que se va a ver: qué es, aún sin agua, y qué se está haciendo.
pub(crate) fn espera_de_visor(s: &State, l: &Lienzo, icono: &'static Icon, que: &str) -> El {
    en_el_centro("espera-visor")
        .child(dibujo(s, l, icono, (0.0, Agua::Marea)))
        .child(haciendo(l, que))
}

/// La frase de lo que se está haciendo, con su olita: ahí no se sabe cuánto falta.
pub(crate) fn haciendo(l: &Lienzo, que: &str) -> El {
    row()
        .gap(12.0)
        .items_center()
        .live_region(rune::LiveRegion::Polite)
        .child(olita(l))
        .child(text(que.to_owned()).font(l.k.ty.ui).color(l.tk.tinta[0]))
}

fn dibujo(s: &State, l: &Lienzo, icono: &'static Icon, agua: (f32, Agua)) -> El {
    let lado = l.k.text_size(64.0);
    tramado(s, l, icono, lado, l.tk.tinta[0], agua, icono.name)
}

/// El mar de la app al pie: donde no hay nada que enseñar no se deja un hueco negro. Quien lo pone tiene que decirlo
/// en [`visor::Visor::agua`], que es lo que lo mueve.
pub(crate) fn sobre_el_agua(s: &State, l: &Lienzo, dentro: El) -> El {
    el().w_full()
        .h_full()
        .child(marea(l, &s.oceano, bajo_el_mensaje(l, 90.0)))
        .child(el().absolute(0.0, 0.0).w_full().h_full().child(dentro))
}

/// La que cabe debajo de lo que se lee, si quedan `libre` puntos.
pub(crate) fn bajo_la_hoja(libre: f32) -> Mar {
    la_que_cabe(libre)
}

/// Lo que se baja una hoja que se lee desde arriba, para no quedar debajo de la cabecera.
const SOBRE_LA_HOJA: f32 = CABECERA + 28.0;

/// La que cabe debajo de la hoja que se ve, por lo que midió: una corta dejaba media ventana vacía.
fn al_pie(s: &State, alto: f32) -> Mar {
    let hoja = otras::este(s).hoja.get();
    if hoja <= 0.0 {
        return Mar::Bajamar;
    }
    bajo_la_hoja(alto - SOBRE_LA_HOJA - hoja - 24.0)
}

/// ¿Hay agua debajo de la hoja? Es lo que contesta en [`visor::Visor::agua`] quien usa [`hoja_sobre_el_agua`].
pub(crate) fn con_agua_al_pie(s: &State) -> bool {
    al_pie(s, otras::este(s).alto()) != Mar::Bajamar
}

/// Una hoja que se lee desde arriba y corre si es larga, con el agua que quepa por debajo.
pub(crate) fn hoja_sobre_el_agua(s: &State, l: &Lienzo, clave: &'static str, hoja: El) -> El {
    let mar = al_pie(s, l.alto);
    let ventana = otras::ventana_de(s);
    let medida = col()
        .key("hoja-medida")
        .w_full()
        .items_center()
        // Al correrla se mueve y mide lo mismo: no hay nada que volver a pintar.
        .on_layout_tx(
            move |s: &mut State, [_, _, _, alto]: [f32; 4], tx: &mut Tx| {
                if (otras::el_de(s, &ventana).hoja.replace(alto) - alto).abs() < 0.5 {
                    tx.live_only();
                } else {
                    tx.request_poll();
                }
            },
        )
        .child(hoja);
    let sala = col()
        .key(clave)
        .w_full()
        .h_full()
        .items_center()
        .px(if l.compacto { 16.0 } else { 32.0 })
        .pt(SOBRE_LA_HOJA)
        .pb(40.0)
        .scroll(ScrollSpec::default())
        .child(medida);
    el().w_full()
        .h_full()
        .children((mar != Mar::Bajamar).then(|| marea(l, &s.oceano, mar)))
        .child(el().absolute(0.0, 0.0).w_full().h_full().child(sala))
}

/// No se puede enseñar, y por qué. La salida es abrirlo fuera.
pub(crate) fn fallo_de_visor(s: &State, l: &Lienzo, icono: &'static Icon, motivo: &str) -> El {
    let dentro = en_el_centro("fallo-visor")
        .child(dibujo(s, l, icono, (0.5, Agua::De(l.tk.warn))))
        .child(
            text(motivo.to_owned())
                .role("alert")
                .font(l.k.ty.body_medium)
                .color(l.tk.tinta[0])
                .align(Align::Center)
                .wrap_anywhere()
                .max_w(440.0),
        )
        .child(
            rune_kit::Button::new(t!("Mostrar en el Finder"))
                .control_size(ControlSize::Large)
                .on_press(visor::mostrar_en_finder)
                .build(&l.k)
                .key("finder-visor"),
        );
    sobre_el_agua(s, l, dentro)
}

fn en_el_centro(clave: &'static str) -> El {
    col()
        .key(clave)
        .w_full()
        .h_full()
        .px(24.0)
        .gap(14.0)
        .center()
}
