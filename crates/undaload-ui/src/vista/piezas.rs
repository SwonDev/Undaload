//! Piezas que comparten las pantallas.

use std::rc::Rc;

use rune::{
    Align, Color, Cursor, Cx, Drag, El, HelpLook, Icon, Key, KeyEvent, Orientation, Phase,
    ScrollSpec, Transition, Tx, col, el, icon, row,
};
use rune_kit::{Button, ButtonSkin, ButtonVariant, Checkbox, IconButton, IconButtonVariant, Kit};

use super::marea::{olita, tramar};
use super::ola::{Lugar, alto_de, ola_viva};
use super::recogida::{Paso, entra_y_se_va};
use super::vidrio::de_vidrio;
use super::{CABECERA, Lienzo};
use crate::disposicion::{DETALLE_MAXIMO, DETALLE_MINIMO};
use crate::formato;
use crate::icons;
use crate::idioma::text;
use crate::state::State;
use crate::theme::{Tokens, relleno_mal};

/// Un botón que es solo un icono dice lo que es: a quien lo oye y, en su ayuda, a quien lo mira.
pub(crate) trait Dice {
    fn dice(self, que: impl Into<String>) -> Self;
    /// En una fila, el rótulo dice solo qué hace: de qué se lee al lado. VoiceOver lo oye entero.
    fn dice_corto(self, corto: &str, entero: impl Into<String>) -> Self;
}

impl Dice for IconButton {
    fn dice(self, que: impl Into<String>) -> Self {
        let que = que.into();
        self.label(crate::idioma::dicho(que.clone()))
            .help(crate::idioma::dicho(que))
    }

    fn dice_corto(self, corto: &str, entero: impl Into<String>) -> Self {
        self.label(crate::idioma::dicho(entero))
            .help(crate::idioma::dicho(corto))
    }
}

/// Lo que tarda en salir la ayuda de un botón con el puntero quieto encima.
const AYUDA: f64 = 0.35;
/// Lo que se tiene para pasar al de al lado y ver la suya sin esperar.
const AYUDA_SEGUIDA: f64 = 0.6;

/// El anillo del foco y las ayudas de los botones, iguales en todas las ventanas. El anillo es el de rune-kit: sin
/// esto los demás controles usan el azul del sistema. Las ayudas de macOS tardan casi dos segundos y no salen con el
/// teclado; estas sí, y así un icono dice lo que es al llegar a él.
pub(crate) fn foco_y_ayudas<S>(cx: &mut Cx<S>, k: &Kit, tk: &Tokens) {
    cx.focus_ring(2.0, 2.0, k.c.border_focus);
    cx.help_look(
        HelpLook::system(tk.dark)
            .fill(tk.cara_de_rotulo())
            .ink(tk.tinta[0])
            .ring(1.0, tk.line[2])
            .radius(tk.r_ctl)
            .padding(8.0, 5.0)
            // Encima: debajo taparía los datos de la fila siguiente.
            .side(rune::Side::Top)
            .gap(6.0)
            .font(k.ty.text_small)
            .max_width(Some(280.0))
            .delay(AYUDA)
            .skip_delay(AYUDA_SEGUIDA)
            .on_focus(true)
            .fade(0.1, 0.08, 0.98),
    );
}

/// La lista y, si hay algo elegido, su ficha al lado; la raya entre las dos se arrastra, o se mueve
/// con las flechas, y con dos pulsaciones vuelve a su anchura. `ancho` es lo que hay para las dos.
///
/// La lista es siempre la misma pieza, con ficha o sin ella. Al abrirla se recoloca de una vez y la ficha entra en un
/// sitio ya vacío; al cerrarla crece pegada a la ficha, que se recoge hacia el borde.
pub fn con_ficha(s: &State, l: &Lienzo, ancho: f32, lista: El, ficha: Option<El>) -> El {
    let (puesto, tope) = medida_de_ficha(s, ancho);
    let paso = paso_de_la_ficha(s, ficha.is_some());
    let lista = el()
        .key("lista-al-lado")
        .h_full()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .child(s.recogida.por_dentro(lista.w_full().h_full()));
    let lista = s.recogida.coloca(lista, ancho - puesto - 1.0, ancho);
    let mut juntas = row().key("ficha-al-lado").w_full().h_full();
    if paso.muelle().is_some() {
        // La ficha se corta donde acaba el panel.
        juntas = juntas.clip_x();
    }
    juntas.child(lista).children(ficha.map(|ficha| {
        let columna = col()
            .key("columna-detalle")
            .w(puesto + 1.0)
            .h_full()
            .pl(1.0)
            .child(el().absolute(0.0, 0.0).w(1.0).h_full().fill(l.tk.line[0]))
            .child(ficha)
            // El último, para que nada de la ficha lo tape.
            .child(tirador(l, puesto, tope));
        entra_y_se_va(s, columna)
    }))
}

/// Qué le pasa a la lista de esta pantalla: si `hay` ficha a su lado y antes no, o al revés.
pub(super) fn paso_de_la_ficha(s: &State, hay: bool) -> Paso {
    s.recogida.mirar(s.pantalla, hay, s.oceano.quieto.get())
}

/// Lo que mide la ficha al lado de una lista en un panel de `ancho`, y lo más que puede medir.
fn medida_de_ficha(s: &State, ancho: f32) -> (f32, f32) {
    let tope = (ancho - DETALLE_MINIMO).clamp(DETALLE_MINIMO, DETALLE_MAXIMO);
    (s.ancho_detalle.clamp(DETALLE_MINIMO, tope), tope)
}

/// Lo que le quita al panel la de un resultado, con su raya: nada si no hay o si va sola.
pub(super) fn lo_que_quita_la_ficha(s: &State, l: &Lienzo) -> f32 {
    if s.ficha().is_none() || l.ancho < super::resultados::DOS_COLUMNAS {
        return 0.0;
    }
    medida_de_ficha(s, ancho_panel(s, l)).0 + 1.0
}

/// La anchura que sigue a esa: la justa, la de serie, una más ancha y la mayor, y vuelta a empezar.
fn otra_anchura(ancho: f32, tope: f32) -> f32 {
    let de_serie = crate::preferencias::DETALLE.min(tope);
    [
        DETALLE_MINIMO,
        de_serie,
        ((de_serie + tope) / 2.0).round(),
        tope,
    ]
    .into_iter()
    .find(|a| *a > ancho + 1.0)
    .unwrap_or(DETALLE_MINIMO)
}

/// El agarre que cambia la anchura de la ficha: cae entero de su lado, donde solo hay margen, y no
/// pisa la barra de la lista. Va en puntos para que un lector de pantalla diga una anchura y no una
/// fracción.
fn tirador(l: &Lienzo, puesto: f32, tope: f32) -> El {
    const PASO: f32 = 16.0;
    const AGARRE: f32 = 16.0;
    let poner =
        move |s: &mut State, ancho: f32| s.ancho_detalle = ancho.clamp(DETALLE_MINIMO, tope);
    el().key("ficha-al-lado-asa")
        .role("separator")
        .orientation(Orientation::Vertical)
        .label(t!("Anchura de la ficha"))
        .range_value(
            f64::from(puesto.round()),
            f64::from(DETALLE_MINIMO),
            f64::from(tope),
        )
        .range_step(f64::from(PASO))
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .w(AGARRE)
        .cursor(Cursor::ResizeEw)
        .focusable(true)
        .focus_ring(2.0, 0.0, l.tk.accent)
        // La ficha está a la derecha: al llevar la raya a la izquierda, crece.
        .on_drag(move |s: &mut State, d: &mut Drag, _: &mut Tx| {
            /// Lo que se puede mover el puntero entre apretar y soltar para que siga siendo un toque.
            const UN_TOQUE: f32 = 3.0;
            if d.phase == Phase::Down {
                d.data = puesto;
            }
            // Pulsar sin arrastrar pasa a la siguiente anchura: no todo el mundo puede arrastrar.
            let un_toque = d.clicks == 1 && d.dx.abs() <= UN_TOQUE && !d.cancelled();
            if d.phase == Phase::Up && un_toque {
                poner(s, otra_anchura(d.data, tope));
            } else {
                poner(s, d.data - d.dx);
            }
        })
        .on_key(move |s: &mut State, tecla: &KeyEvent, _: &mut Tx| {
            let ancho = match tecla.key {
                Key::Left => puesto + PASO,
                Key::Right => puesto - PASO,
                Key::Home => DETALLE_MINIMO,
                Key::End => tope,
                _ => return false,
            };
            poner(s, ancho);
            true
        })
        .on_step(move |s: &mut State, pasos: i32, _: &mut Tx| {
            poner(s, puesto + pasos as f32 * PASO);
        })
        .on_set_value(move |s: &mut State, ancho: f64, _: &mut Tx| {
            if ancho.is_finite() {
                poner(s, ancho as f32);
            }
        })
        .on_double_press(|s: &mut State| s.ancho_detalle = crate::preferencias::DETALLE)
}

/// Ancho máximo cómodo para listas de ajustes y fuentes en pantallas anchas.
pub const ANCHO_AJUSTES: f32 = 900.0;
/// Ancho máximo cómodo para tablas y tarjetas en pantallas muy anchas (`2560` pt).
pub const ANCHO_LISTA: f32 = 1240.0;

/// Cabecera del panel centrada en `max` pt en pantallas muy anchas, manteniendo el arrastre en todo
/// lo ancho.
pub fn cabecera_en(l: &Lienzo, titulo: &str, max: f32) -> (El, El) {
    cabecera_con_vuelta(l, titulo, max, None)
}

/// La misma, con la flecha de volver delante del título.
pub fn cabecera_con_vuelta(l: &Lienzo, titulo: &str, max: f32, vuelta: Option<El>) -> (El, El) {
    let exterior = row()
        .key("cabecera")
        .w_full()
        .h(CABECERA)
        .px(margen(l))
        .items_center()
        .justify_center()
        .window_drag();
    let interior = row()
        .w_full()
        .max_w(max)
        .h_full()
        .gap(12.0)
        .items_center()
        .children(vuelta)
        .child(
            text(titulo)
                .role("heading")
                .font(l.k.ty.body_medium)
                .color(l.tk.tinta[0])
                .truncate()
                .grow(1.0),
        );
    (exterior, interior)
}

/// Lo que mide el panel de trabajo: la ventana menos el lateral.
pub fn ancho_panel(s: &State, l: &Lienzo) -> f32 {
    let lateral = if l.compacto {
        0.0
    } else {
        s.lateral.shown_width() + 8.0
    };
    l.ancho - lateral
}

/// Cabecera del panel: título y, al final, sus controles. Sirve para mover la ventana.
pub fn cabecera(l: &Lienzo, titulo: &str) -> El {
    row()
        .key("cabecera")
        .w_full()
        .h(CABECERA)
        .px(margen(l))
        .gap(12.0)
        .items_center()
        .window_drag()
        .child(if titulo.is_empty() {
            // Sin título no hay encabezado que anunciar, solo el hueco.
            el().grow(1.0)
        } else {
            text(titulo)
                .role("heading")
                .font(l.k.ty.body_medium)
                .color(l.tk.tinta[0])
                .truncate()
                .grow(1.0)
        })
}

/// Margen lateral del panel.
pub fn margen(l: &Lienzo) -> f32 {
    if l.compacto { 16.0 } else { 24.0 }
}

/// Columna con desplazamiento que ocupa lo que queda del panel.
pub fn cuerpo(l: &Lienzo, clave: &'static str) -> El {
    col()
        .key(clave)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(margen(l))
        .pb(24.0)
        .deslizar(l)
}

/// Con la letra bastante más grande que la de serie, lo que iba al lado va debajo: en el mismo ancho cabe menos.
pub fn letra_grande(l: &Lienzo) -> bool {
    l.k.text_scale() > 1.1
}

/// Lo que se desplaza en una pantalla. Con algo flotando debajo acaba antes que el panel, y ahí la última
/// fila a la vista se apaga en vez de cortarse a media línea.
pub trait Desliza {
    fn deslizar(self, l: &Lienzo) -> Self;
    /// Una tira de fichas en una sola línea. El lado por el que sigue se apaga: es lo que dice que hay más.
    fn deslizar_de_lado(self) -> Self;
}

impl Desliza for El {
    fn deslizar(self, l: &Lienzo) -> Self {
        const FUNDIDO: f32 = 20.0;
        let clave = self.key_ref().map(str::to_owned);
        let mut caja = self.scroll(ScrollSpec::default());
        // Al volver a este sitio se sigue por donde se iba.
        if let (Some((donde, lugar)), Some(clave)) = (l.donde.clone(), clave) {
            caja = caja.chain_scroll_offset(move |p| donde.apuntar(&lugar, &clave, p.offset[1]));
        }
        // Lo que se alcanza con el tabulador no se queda debajo de lo que se apaga.
        caja.scroll_margin(FUNDIDO).scroll_edge_fade(FUNDIDO)
    }

    fn deslizar_de_lado(self) -> Self {
        const FUNDIDO: f32 = 24.0;
        self.scroll_x()
            .scroll_margin(FUNDIDO)
            .scroll_edge_fade(FUNDIDO)
    }
}

/// Lo que se está yendo se ve donde estaba, apagado, y ya no se puede tocar. Quién lo dice en voz alta es el aviso.
pub fn apagada(pieza: El, se_va: bool) -> El {
    const QUEDA: f32 = 0.36;
    if se_va {
        pieza.opacity(QUEDA).inert().a11y_hidden()
    } else {
        pieza
    }
}

/// Los botones de algo que se está yendo: no se ven, y guardan su sitio para que nada se mueva.
pub fn sin_verse(botones: El, se_va: bool) -> El {
    if se_va {
        botones.opacity(0.0).inert()
    } else {
        botones
    }
}

/// Línea divisoria nítida de un punto.
pub fn linea(l: &Lienzo) -> El {
    el().w_full().h(1.0).fill(l.tk.line[0]).hairline()
}

/// Pantalla sin nada: qué pasa, qué hacer y la marea en calma.
pub fn vacio(s: &State, l: &Lienzo, titulo: &str, explicacion: &str, accion: Option<El>) -> El {
    col()
        .key("vacio")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(mensaje(s, l, titulo, explicacion, accion))
}

/// Lo que se está haciendo mientras se ven los huecos de lo que va a llegar. Sale solo si se alarga: a lo que llega enseguida
/// le bastan los huecos. Flota sobre ellos, y al irse no se mueve nada.
pub fn tarda(s: &State, l: &Lienzo, dicho: &str) -> El {
    /// Desde aquí ya se pregunta uno si pasa algo.
    const SE_NOTA: f32 = 1.2;
    let v = &l.en_vidrio();
    let caja = row().px(16.0).py(10.0).gap(10.0).items_center();
    let caja = cristal(l, caja)
        .child(super::marea::olita(v))
        .child(text(dicho.to_owned()).font(l.k.ty.ui).color(v.tk.tinta[0]));
    let sitio = row()
        .key("tarda")
        .absolute(0.0, 0.0)
        .w_full()
        .pt(120.0)
        .px(margen(l))
        .justify_center()
        .inert()
        // Quien lo oye ya lo sabe por lo que lo envuelve.
        .a11y_hidden()
        .child(caja);
    if s.oceano.quieto.get() {
        return sitio.transition(Transition::none());
    }
    sitio.transition(Transition::opacity()).enter_delay(SE_NOTA)
}

/// Algo que aún se está leyendo, con su nombre: decir que no hay nada antes de haber mirado no es verdad. Casi siempre
/// llega antes de que esto asome, y entonces no se ve.
pub fn leyendo(s: &State, l: &Lienzo, clave: &'static str, dicho: &'static str) -> El {
    const ASOMA: f32 = 0.3;
    let linea = row()
        .gap(10.0)
        .items_center()
        .child(super::marea::olita(l))
        .child(dato(l, dicho));
    let linea = if s.oceano.quieto.get() {
        linea.transition(Transition::none())
    } else {
        linea.transition(Transition::opacity()).enter_delay(ASOMA)
    };
    col()
        .key(clave)
        .role("status")
        .label(crate::idioma::dicho(dicho))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .pb(franja_del_agua(l))
        .child(linea)
}

/// El mismo mensaje cuando no ha contestado nadie: la ola va en ámbar. El agua informa, y no es lo mismo que no haya
/// nada que no haber podido mirarlo.
pub fn sin_respuesta(
    s: &State,
    l: &Lienzo,
    titulo: &str,
    explicacion: &str,
    accion: Option<El>,
) -> El {
    let mut tk = (*l.tk).clone();
    tk.puntos = [tk.warn; 4];
    let l = &Lienzo {
        tk: Rc::new(tk),
        ..l.clone()
    };
    mensaje(s, l, titulo, explicacion, accion)
}

/// El sitio de una pantalla sin nada, y lo que se dice en ella con sus botones: se miden para saber qué cabe.
pub(super) const SIN_NADA: &str = "sin-nada-sitio";
pub(super) const LO_DICHO: &str = "sin-nada-dicho";

/// Lo que se separa la ola de lo que se dice.
const BAJO_LA_OLA: f32 = 8.0;

/// Cuánto mide de ancho la ola de una pantalla sin nada, si cabe, y qué se deja debajo para el agua. En una ventana baja
/// primero cede lo de debajo, luego se encoge la ola y al final no sale: lo que se dice y los botones, siempre.
fn lo_que_cabe(s: &State, l: &Lienzo) -> (Option<f32>, f32) {
    const OLA: f32 = 180.0;
    /// Más pequeña no se sabe qué es.
    const OLA_MINIMA: f32 = 84.0;
    // En Modelos va debajo de los filtros, en un sitio a su medida: el agua cae fuera de él.
    let franja = if super::en_explorar(s) {
        0.0
    } else {
        franja_del_agua(l)
    };
    let Some([sitio, dicho]) = l.sin_nada else {
        return (Some(OLA), franja);
    };
    let queda = sitio - dicho - BAJO_LA_OLA;
    let entera = alto_de(OLA);
    if queda >= entera {
        return (Some(OLA), (queda - entera).min(franja));
    }
    let ancho = (OLA * queda / entera).floor();
    if ancho >= OLA_MINIMA {
        return (Some(ancho), 0.0);
    }
    (None, (sitio - dicho).clamp(0.0, franja))
}

/// Lo que queda debajo de lo que se dice en una pantalla sin nada, si se está viendo una: el agua no pasa de ahí.
pub(super) fn bajo_lo_dicho(s: &State, l: &Lienzo) -> Option<f32> {
    let [sitio, dicho] = l.sin_nada?;
    let (ola, debajo) = lo_que_cabe(s, l);
    let ola = ola.map_or(0.0, |ancho| alto_de(ancho) + BAJO_LA_OLA);
    Some(debajo + (sitio - ola - dicho - debajo).max(0.0) * 0.5)
}

/// Un mensaje centrado bajo la ola de la portada. Si ni sin ella cabe, se desliza.
pub fn mensaje(s: &State, l: &Lienzo, titulo: &str, explicacion: &str, accion: Option<El>) -> El {
    let (ola, debajo) = lo_que_cabe(s, l);
    let mut dicho = col()
        .key(LO_DICHO)
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            text(titulo)
                .role("heading")
                .font(l.k.ty.body_medium)
                .color(l.tk.tinta[0])
                .wrap_anywhere()
                .align(Align::Center)
                .max_w(440.0)
                .mt(12.0),
        )
        .child(
            text(explicacion)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .wrap()
                .max_w(380.0)
                .align(Align::Center),
        );
    if let Some(accion) = accion {
        dicho = dicho.child(accion.mt(12.0));
    }
    let sitio = col().key(SIN_NADA).w_full().grow(1.0).min_h(0.0);
    if l.sin_nada.is_some_and(|[sitio, dicho]| dicho > sitio) {
        return sitio
            .scroll(ScrollSpec::default())
            .child(col().w_full().px(margen(l)).child(dicho));
    }
    sitio.child(
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .px(margen(l))
            .gap(BAJO_LA_OLA)
            .center()
            .children(ola.map(|ancho| ola_viva(s, l, Lugar::Vacio, ancho)))
            .child(dicho)
            .pb(debajo),
    )
}

/// Lo que un mensaje deja libre al pie para el agua. Lo que flota va sobre ella: el mensaje no se mueve al llegar un aviso.
pub(super) fn franja_del_agua(l: &Lienzo) -> f32 {
    (200.0 - l.flota).max(0.0)
}

/// La barra de una ficha: el nombre de lo elegido y cómo salir. `volver` es lo que dice el botón si
/// la ficha ocupa la pantalla.
pub fn barra_de_ficha(
    l: &Lienzo,
    nombre: String,
    entero: String,
    volver: Option<&'static str>,
    al_cerrar: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    barra_de_ficha_con(l, nombre, entero, volver, Vec::new(), al_cerrar)
}

/// La misma, con algo más que hacer al lado del nombre.
pub(super) fn barra_de_ficha_con(
    l: &Lienzo,
    nombre: String,
    entero: String,
    volver: Option<&'static str>,
    mandos: Vec<El>,
    al_cerrar: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let solo = volver.is_some();
    let al_cerrar = Rc::new(al_cerrar);
    let con_escape = Rc::clone(&al_cerrar);
    let cerrar = IconButton::new(if solo { &icons::VOLVER } else { &icons::QUITAR })
        .variant(IconButtonVariant::GhostMuted)
        .control_size(rune_kit::ControlSize::Large)
        .dice(volver.unwrap_or(t!("Cerrar el detalle")))
        .on_press(move |s: &mut State, tx: &mut Tx| al_cerrar(s, tx))
        .build(&l.k)
        .key("cerrar-detalle");
    let nombre = text(nombre)
        .role("heading")
        .font(l.k.ty.body_medium)
        .color(l.tk.tinta[0])
        .wrap_anywhere()
        .max_lines(2)
        .help_when_truncated(entero)
        .grow(1.0)
        .min_w(0.0);
    let barra = row()
        .key("cabecera")
        .w_full()
        .py(6.0)
        .gap(8.0)
        .items_center()
        .window_drag()
        // Aquí y no en cada ficha: a tres se les había olvidado.
        .on_escape(move |s: &mut State, tx: &mut Tx| con_escape(s, tx));
    if solo {
        barra.child(cerrar).child(nombre).children(mandos)
    } else {
        barra.child(nombre).children(mandos).child(cerrar)
    }
}

/// La ficha: su contenido pasa por debajo de una barra de vidrio que flota arriba. `barra` recibe
/// el lienzo con el que se escribe sobre vidrio.
pub fn ficha_con_barra(l: &Lienzo, barra: impl FnOnce(&Lienzo) -> El, cuerpo: El) -> El {
    const AIRE: f32 = 8.0;
    el().w_full()
        .h_full()
        .child(
            cuerpo
                .h_full()
                .pt(l.barra_ficha + 3.0 * AIRE)
                // Al pie, lo que sigue se adivina en vez de cortarse a media línea.
                .scroll_edge_fade(28.0),
        )
        .child(
            row().absolute(0.0, 0.0).w_full().px(AIRE).pt(AIRE).child(
                de_vidrio(
                    l,
                    14.0,
                    barra(&l.en_vidrio())
                        .h_fit()
                        .min_h(CABECERA - 2.0 * AIRE)
                        .pl(14.0)
                        .pr(4.0),
                )
                .key("barra-ficha"),
            ),
        )
}

/// Radio de las piezas de vidrio.
pub const VIDRIO: f32 = 22.0;

/// Una pieza de vidrio líquido que flota sobre lo demás. Lo que lleve dentro se pinta con
/// [`Lienzo::en_vidrio`], cuyas tintas se leen con cualquier cosa detrás.
pub fn cristal(l: &Lienzo, caja: El) -> El {
    de_vidrio(l, VIDRIO, caja)
}

/// Aspecto del botón principal: uno por pantalla.
pub fn principal(k: &Kit, tk: &Tokens) -> ButtonSkin {
    lleno(k, tk.accent_fill)
}

/// El del botón que confirma que algo se quita o se borra: es el lleno de su cuadro, y en rojo.
pub fn peligro(k: &Kit) -> ButtonSkin {
    lleno(k, relleno_mal())
}

fn lleno(k: &Kit, relleno: Color) -> ButtonSkin {
    let blanco = Color::srgb_u8(255, 255, 255);
    let negro = Color::srgb_u8(0, 0, 0);
    ButtonSkin::for_variant(k, ButtonVariant::Neutral)
        .fill(relleno)
        .hover(relleno.mix(blanco, 0.08))
        .pressed(relleno.mix(negro, 0.12))
        .ink(blanco)
        .icon(blanco)
}

/// Lo menos que mide algo que se pulsa, en cualquier sentido.
pub const DIANA: f32 = 24.0;

/// Lo que un botón pequeño se pasa de los 20 puntos que mide en la fila, por cada lado: se pulsa en 24 y nadie de su
/// lado se mueve.
pub const SOBRA: f32 = -2.0;

/// Para lo que se pulsa y mide de alto un renglón: se pulsa desde un poco más arriba y más abajo, sin ocupar más.
pub trait Diana {
    fn diana(self) -> Self;
}

impl Diana for El {
    fn diana(self) -> Self {
        // Con el relleno, un renglón se queda en 23,5: el mínimo pone lo que falta.
        self.py(2.0).my(-2.0).min_h(DIANA)
    }
}

/// Lo que se pulsa y mide lo que su letra: con la lista compacta también son 24, y lo que falta sale por arriba y por abajo
/// sin mover a nadie.
pub(super) fn de_alto(l: &Lienzo, pieza: El) -> El {
    let suyo = l.k.text_size(DIANA);
    if suyo < DIANA {
        pieza.h(DIANA).my((suyo - DIANA) / 2.0)
    } else {
        pieza.h(suyo)
    }
}

/// Un botón de icono pequeño del lateral: se pulsa en los 24 puntos de los demás y ocupa los 20 de siempre, así que su
/// dibujo no se mueve de donde está.
pub(super) fn del_lateral(boton: El) -> El {
    boton.mx(-2.0).my(-2.0)
}

/// Una casilla con su frase al lado, que pasa a otro renglón si no cabe: cortada, no se sabe qué se marca.
pub fn casilla(marcada: bool, frase: impl Into<String>) -> Checkbox {
    Checkbox::new(marcada)
        .label(crate::idioma::dicho(frase))
        .wrap()
}

/// Con el anillo del foco por dentro: en una tira o una lista que se desplaza, el de fuera sale cortado.
pub(crate) fn anillo_por_dentro(l: &Lienzo, pieza: El) -> El {
    pieza.focus_ring(2.0, -2.0, l.k.c.border_focus)
}

/// Una de las que llevan a otro apartado: la elegida, con un velo; sin marco, que es de los filtros.
pub fn pestana(l: &Lienzo, nombre: &str, elegida: bool) -> El {
    let pieza = el()
        .role("button")
        .label(crate::idioma::dicho(nombre.to_owned()))
        .checked(elegida)
        .h(l.k.text_size(26.0))
        .px(9.0)
        .center()
        .radius(l.tk.r_chip)
        .press_scale(0.97)
        .child(
            text(nombre.to_owned())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[usize::from(!elegida)]),
        );
    let pieza = anillo_por_dentro(l, pieza);
    if elegida {
        pieza.fill(l.tk.fill[2])
    } else {
        pieza.hover_fill(l.tk.fill[1])
    }
}

/// En qué lado cae un botón que es solo texto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lado {
    /// Empieza donde el texto de encima.
    Izquierdo,
    /// Acaba en el borde.
    Derecho,
}

/// Un botón pequeño y sin fondo. Su relleno solo se ve al señalarlo, así que el texto se alinea con su columna.
pub fn de_texto(
    l: &Lienzo,
    nombre: impl Into<String>,
    lado: Lado,
    con: impl FnOnce(Button) -> Button,
) -> El {
    let boton = Button::new(crate::idioma::dicho(nombre))
        .variant(ButtonVariant::Ghost)
        .control_size(rune_kit::ControlSize::Small);
    a_su_columna(con(boton).build(&l.k), lado)
}

/// El mando de una fila que es solo texto, de los de siempre: acaba en el borde de la fila.
pub fn al_borde(boton: El) -> El {
    /// El relleno de `theme.rs` para los de tamaño corriente.
    const RELLENO: f32 = 14.0;
    boton.mr(-RELLENO)
}

/// Lo mismo para uno pequeño ya hecho.
pub fn a_su_columna(boton: El, lado: Lado) -> El {
    /// El de `theme.rs` para los botones pequeños.
    const RELLENO: f32 = 12.0;
    match lado {
        Lado::Izquierdo => boton.ml(-RELLENO),
        Lado::Derecho => boton.mr(-RELLENO),
    }
}

/// «Ver» o «Escuchar», igual en todas partes: con su triángulo y neutro en una fila; lleno, solo en la ficha.
pub fn ver(palabra: impl Into<String>) -> Button {
    let palabra = palabra.into();
    let con_triangulo = suena_o_se_ve(&palabra);
    let boton = Button::new(crate::idioma::dicho(palabra));
    if con_triangulo {
        boton.icon(&icons::SEGUIR)
    } else {
        boton
    }
}

/// Un botón que dice con qué tecla se hace lo mismo, en su cajita. En la frase, entre paréntesis, no se leía como tecla.
pub fn con_tecla(l: &Lienzo, boton: Button, tecla: &'static str) -> Button {
    let (letra, radio, lado) = (l.k.ty.text_small, l.tk.r_chip, l.k.text_size(18.0));
    boton.shortcut(tecla).trailing_with(move |tinta| {
        row()
            .h(lado)
            .min_w(lado)
            .px(4.0)
            .center()
            .radius(radio)
            .border(1.0, tinta.alpha(0.4))
            .a11y_hidden()
            .child(text(tecla).font(letra).color(tinta))
    })
}

/// ¿Es lo de un vídeo o un audio? Lo que se lee no lleva triángulo.
pub fn suena_o_se_ve(palabra: &str) -> bool {
    // «Ver» se dice de dos maneras en inglés: una foto se mira y un vídeo se ve.
    [t!("Ver"), t!("Ver"; "un vídeo"), t!("Escuchar")].contains(&palabra)
}

/// El texto de ayuda de un campo, separado del cursor para que no pise su primera letra.
pub fn ayuda(texto: &str) -> String {
    format!("\u{2009}\u{2009}{texto}")
}

/// Un icono centrado en el primer renglón del texto pequeño que lleva al lado.
fn al_renglon(l: &Lienzo, icono: &'static Icon, color: Color) -> El {
    let lado = l.dibujo(14.0);
    let alto = l.k.ty.text_small.line_height;
    icon(icono, lado)
        .color(color)
        .mt(((alto - lado) / 2.0).round())
}

/// Icono pequeño con un texto al lado, para estados.
pub fn estado(l: &Lienzo, icono: &'static Icon, texto: impl Into<String>, color: Color) -> El {
    row()
        .gap(6.0)
        .items_start()
        .min_w(0.0)
        .child(al_renglon(l, icono, color))
        .child(
            text(formato::juntas(&undaload_idioma::frase(&texto.into())))
                .font(l.k.ty.text_small)
                .color(color)
                .wrap()
                .shrink(),
        )
}

/// Lo mismo en un solo renglón, para las filas que no pueden crecer; entero, al dejar el puntero encima.
pub fn estado_corto(
    l: &Lienzo,
    icono: &'static Icon,
    texto: impl Into<String>,
    color: Color,
) -> El {
    let texto = crate::idioma::dicho(texto);
    row()
        .gap(6.0)
        .items_start()
        .min_w(0.0)
        .child(al_renglon(l, icono, color))
        .child(
            text(texto.clone())
                .font(l.k.ty.text_small)
                .color(color)
                .truncate()
                .help_when_truncated(texto)
                .shrink(),
        )
}

/// Texto secundario.
///
/// Para que ocupe los renglones que haga falta, `.max_lines(0)`. Con `.wrap()` sigue puesto el corte, y si el espacio
/// del final del primer renglón no cabía, se quedaba en ese renglón con puntos suspensivos.
pub fn dato(l: &Lienzo, texto: impl Into<String>) -> El {
    text(formato::juntas(&undaload_idioma::frase(&texto.into())))
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[2])
        .truncate()
}

/// Lo que se está haciendo en un cuadro, junto a su ola, hasta que haya algo que enseñar.
pub(super) fn esperando(l: &Lienzo, que: &str) -> El {
    row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(olita(l))
        .child(dato(l, que))
}

/// ¿Es una frase, y no un dato? Se entiende aunque le falte el final. Lo que empieza por una cifra es un dato por largo que
/// sea: de «140 personas la comparten», «140 perso…» no dice nada.
pub(super) fn es_frase(parte: &str) -> bool {
    const LETRAS: usize = 24;
    let cifra = |p: &str| p.starts_with(|c: char| c.is_ascii_digit());
    parte.chars().count() > LETRAS && !parte.split([' ', '\u{a0}']).take(2).any(cifra)
}

/// Los datos de una fila en un renglón. Sin sitio para todos se quitan enteros, del final hacia delante: medio dato no dice
/// nada, y cortar el primero deja sin saber de qué se habla. Los que no caben pasan a un renglón que no se ve.
pub fn por_piezas(l: &Lienzo, partes: Vec<String>) -> El {
    /// Lo que tiene que quedar libre para empezar una.
    const ASOMA: f32 = 72.0;
    let pieza = |(i, parte): (usize, String)| {
        let frase = i > 0 && es_frase(&parte);
        let suya = if i == 0 {
            dato(l, parte)
        } else {
            dato(l, format!(" · {parte}"))
        };
        if frase {
            suya.flex_basis(ASOMA).grow(1.0).min_w(0.0)
        } else {
            suya.shrink_by(0.0).max_w_full()
        }
    };
    row()
        .key("datos")
        .w_full()
        .h(l.k.ty.text_small.line_height)
        .flex_wrap()
        .clip_y()
        .children(partes.into_iter().enumerate().map(pieza))
}

/// Algo que no se ha podido leer, dicho en su sitio y con salida. Lo que ya se enseñaba sigue debajo: vacío
/// y «no se ha podido leer» no son lo mismo.
pub fn percance(
    l: &Lienzo,
    clave: &str,
    dicho: String,
    salidas: impl IntoIterator<Item = El>,
) -> El {
    let salidas: Vec<El> = salidas.into_iter().collect();
    let frase = estado(l, &icons::ALERTA, dicho.clone(), l.tk.warn);
    // En estrecho, dos botones al lado dejarían la frase en una columna de tres letras.
    let caja = if l.compacto && salidas.len() > 1 {
        col()
            .gap(6.0)
            .child(frase.w_full())
            .child(row().gap(8.0).children(salidas))
    } else {
        row()
            .gap(8.0)
            .items_center()
            .child(frase.grow(1.0).flex_basis(0.0).min_w(0.0))
            .children(salidas)
    };
    caja.key(clave.to_owned())
        .role("alert")
        .label(crate::idioma::dicho(dicho))
        .w_full()
        .py(8.0)
}

/// Fila «etiqueta — valor» de una ficha.
pub fn ficha(l: &Lienzo, etiqueta: &str, valor: impl Into<String>) -> El {
    // Un nombre con guiones bajos no tiene espacios por los que partirse.
    let valor = text(formato::partible(&formato::juntas(&valor.into())))
        .font(l.k.ty.ui)
        .color(l.tk.tinta[0])
        .wrap_anywhere()
        .min_w(0.0)
        .grow(1.0);
    let etiqueta = text(etiqueta).font(l.k.ty.ui).color(l.tk.tinta[1]);
    if letra_grande(l) {
        // Al lado, «36 min» se partiría por la mitad.
        return col()
            .w_full()
            .py(8.0)
            .gap(2.0)
            .child(etiqueta)
            .child(row().w_full().child(valor));
    }
    row()
        .w_full()
        .py(8.0)
        .gap(12.0)
        .items_start()
        .child(etiqueta.w(l.k.text_size(112.0)).shrink_by(0.0))
        .child(valor)
}

/// Cuánto lleva algo, en agua: puntos sobre un cauce tenue. Quieto no pide fotogramas; con el mar de su pantalla en
/// marcha, corren.
pub(crate) fn progreso_tramado(s: &State, l: &Lienzo, fraccion: f32, alto: f32) -> El {
    // Con menos alto, los puntos de siempre no llegarían a dos por columna.
    let punto = if alto < 12.0 { 2.5 } else { 3.5 };
    let agua = el().absolute(0.0, 0.0).w_full().h_full().fill(Color {
        a: 0.92,
        ..l.tk.accent
    });
    el().h(alto)
        .min_w(60.0)
        .radius(alto / 2.0)
        .fill(l.tk.fill[2])
        .clip_rounded(alto / 2.0)
        .child(
            el().w_frac(fraccion.clamp(0.015, 1.0))
                .h(alto)
                .child(tramar(&l.tk.puntos, &s.oceano, agua, punto)),
        )
}

/// El avance de algo que tarda minutos, debajo de su frase. `que` es lo que se lee en alto.
pub(crate) fn avance_largo(s: &State, l: &Lienzo, fraccion: f32, que: impl Into<String>) -> El {
    const ALTO: f32 = 8.0;
    let fraccion = fraccion.clamp(0.0, 1.0);
    progreso_tramado(s, l, fraccion, ALTO)
        .w_full()
        .role("progressbar")
        .label(crate::idioma::dicho(que))
        .range_value(f64::from((fraccion * 100.0).round()), 0.0, 100.0)
}

/// Cuántos hay, detrás de un nombre: siempre así, sin paréntesis, puntos ni dos puntos.
pub fn cuenta(l: &Lienzo, cuantos: usize) -> El {
    dato(l, formato::cantidad(cuantos as u64))
        .font_features([(*b"tnum", 1)])
        .shrink_by(0.0)
}

/// Título de un grupo dentro de una pantalla.
pub fn grupo(l: &Lienzo, titulo: &str) -> El {
    text(titulo)
        .role("heading")
        .font(l.k.ty.text_small_medium)
        .color(l.tk.tinta[1])
}
