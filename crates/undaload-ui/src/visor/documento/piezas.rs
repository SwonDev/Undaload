//! Lo que comparten el lector, el PDF y los demás: botones, cajones y avisos.

use crate::idioma::text;
use rune::{Align, El, Icon, ScrollSpec, Side, Tx, col, el, row};
use rune_kit::{ControlSize, IconButton, IconButtonVariant};

use crate::icons;
use crate::menus::{self, Sobre};
use crate::state::State;
use crate::visor::{Visor, con};
use crate::vista::piezas::Dice as _;
use crate::vista::{CABECERA, Lienzo, cristal};

/// Ancho de un cajón.
const CAJON: f32 = 320.0;

/// Pone una barra al lado de lo que se acaba de seleccionar, por donde ha quedado el puntero y sin taparlo: debajo si se ha
/// ido hacia abajo, y si no, encima. `desde` es la altura a la que se empezó.
pub(super) fn junto_a_lo_seleccionado(barra: El, donde: [f32; 2], desde: f32) -> El {
    /// Del puntero al borde de su renglón, con algo de aire.
    const RENGLON: f32 = 22.0;
    let (arriba, abajo) = (donde[1].min(desde) - RENGLON, donde[1].max(desde) + RENGLON);
    let lado = if donde[1] - desde > RENGLON / 2.0 {
        Side::Bottom
    } else {
        Side::Top
    };
    barra.anchored_rect(
        [donde[0], arriba, 1.0, abajo - arriba],
        lado,
        Align::Center,
        4.0,
    )
}

/// Un botón de icono que hace algo con el visor `V`. Con `puesto`, se ve que está en marcha.
pub(crate) fn boton<V: Visor>(
    l: &Lienzo,
    icono: &'static Icon,
    nombre: &str,
    clave: impl Into<String>,
    puesto: bool,
    hacer: impl Fn(&mut V, &mut State, &mut crate::visor::Pase, &mut Tx) + 'static,
) -> El {
    IconButton::new(icono)
        .variant(if puesto {
            IconButtonVariant::Neutral
        } else {
            IconButtonVariant::Ghost
        })
        .control_size(ControlSize::Large)
        .dice(nombre)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            con::<V>(s, tx, |v, s, pase, tx| hacer(v, s, pase, tx));
        })
        .build(&l.k)
        .key(clave.into())
}

/// Lo que mide [`boton`].
const LADO: f32 = 28.0;

/// Una fila que se pulsa entera y lleva a la derecha un botón suyo. Van uno al lado del otro, aunque se vea dentro: a un
/// botón metido en otro no se llega con el teclado, y VoiceOver no lo dice.
pub(crate) fn fila_con_boton(l: &Lienzo, clave: &str, fila: El, suyo: El) -> El {
    el().key(format!("fila-{clave}"))
        .role("listitem")
        .w_full()
        .hover_group_pointer()
        .child(
            fila.key(clave.to_owned())
                .role("button")
                .w_full()
                .gap(10.0)
                .px(8.0)
                .py(9.0)
                .items_start()
                .radius(l.tk.r_ctl)
                // También con el puntero en su botón, que está encima.
                .group_fill(l.tk.fill[1])
                .child(el().size(LADO, LADO)),
        )
        .child(suyo.pin(None, Some(9.0), Some(8.0), None))
}

/// El botón de más opciones: el mismo menú que el del botón derecho.
pub(crate) fn de_menu(l: &Lienzo, clave: &'static str) -> El {
    IconButton::new(&icons::MAS_OPCIONES)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .dice(t!("Más"))
        .on_press(move |s: &mut State, tx: &mut Tx| menus::abrir(s, Sobre::Visor, clave, tx))
        .build(&l.k)
        .key(clave)
}

/// Un panel de vidrio a la izquierda, con su título. En estrecho ocupa el ancho entero.
pub(crate) fn cajon(l: &Lienzo, clave: &'static str, titulo: &str, cuerpo: El) -> El {
    let ancho = if l.compacto { l.ancho - 20.0 } else { CAJON };
    let caja = col()
        .w(ancho)
        .h(l.alto - CABECERA - 28.0)
        .pt(16.0)
        .child(cabeza(l, titulo))
        .child(
            col()
                .key(format!("{clave}-dentro"))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(12.0)
                .pt(8.0)
                .pb(16.0)
                .scroll(ScrollSpec::default())
                .scroll_edge_fade(20.0)
                .child(cuerpo),
        );
    row()
        .key(clave)
        .role("complementary")
        .label(crate::idioma::dicho(titulo.to_owned()))
        .absolute(10.0, CABECERA + 12.0)
        .child(cristal(l, caja))
}

/// Un panel de vidrio que cuelga de los botones de la cabecera.
pub(crate) fn desde_arriba(
    l: &Lienzo,
    clave: &'static str,
    titulo: &str,
    ancho: f32,
    cuerpo: El,
) -> El {
    let ancho = if l.compacto { l.ancho - 20.0 } else { ancho };
    let caja = col()
        .w(ancho)
        .max_h(l.alto - CABECERA - 28.0)
        .pt(16.0)
        .child(cabeza(l, titulo))
        .child(
            col()
                .key(format!("{clave}-dentro"))
                .w_full()
                .min_h(0.0)
                .px(18.0)
                .pt(10.0)
                .pb(18.0)
                .scroll(ScrollSpec::default())
                .child(cuerpo),
        );
    row()
        .key(clave)
        .role("group")
        .label(crate::idioma::dicho(titulo.to_owned()))
        .pin(None, Some(CABECERA + 12.0), Some(10.0), None)
        .child(cristal(l, caja))
}

fn cabeza(l: &Lienzo, titulo: &str) -> El {
    row()
        .w_full()
        .pl(20.0)
        .pr(12.0)
        .items_center()
        .child(
            text(titulo.to_owned())
                .role("heading")
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .grow(1.0),
        )
        .child(
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::Ghost)
                .dice(t!("Cerrar (Esc)"))
                .on_press(crate::visor::escapar)
                .build(&l.k)
                .key("cerrar-panel"),
        )
}

/// No hay nada que enseñar, y por qué.
pub(crate) fn nada(l: &Lienzo, por_que: &str) -> El {
    row().w_full().px(8.0).py(20.0).child(
        text(por_que.to_owned())
            .font(l.k.ty.ui)
            .color(l.tk.tinta[1])
            .align(Align::Center)
            .wrap()
            .w_full(),
    )
}

/// El de una lista en el que se está: VoiceOver lo dice.
pub(crate) fn aqui(fila: El, es_este: bool) -> El {
    if es_este {
        fila.current(rune::Current::Location)
    } else {
        fila
    }
}
