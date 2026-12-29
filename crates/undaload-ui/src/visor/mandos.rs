//! Los mandos que comparten el lector de cómics y el visor de imágenes: la barra por la que se va de una a
//! otra, la tira de miniaturas, los paneles y los letreros. Mismos sitios y mismas maneras que el reproductor.

use crate::idioma::text;
use rune::{
    Align, Color, Curve, Drag, Easing, El, Phase, PointerEvent, ScrollSpec, TextStyle, Transition,
    Tx, VisibleRows, col, el, icon, row,
};
use rune_kit::{
    Button, ControlSize, IconButton, IconButtonVariant, Kit, Slider, Switch, TextInput,
};
use undaload_estampas::Obra;

use super::hojear::Pasar;
use super::mesa::Mesa;
use super::{Visor, con};
use crate::icons;
use crate::state::State;
use crate::vista::piezas::{DIANA, Dice as _};
use crate::vista::tira::{self, Cabida};
use crate::vista::{
    CABECERA, Lienzo, Mar, cristal, ficha_de_visor, haciendo, marea_en, portadas, principal,
    sobre_el_agua,
};

/// Alto de lo que se agarra, del carril y del tirador de la barra, como los del reproductor.
const AGARRE: f32 = 24.0;
const CARRIL: f32 = 4.0;
const TIRADOR: f32 = 14.0;
/// Lo que ocupa la cápsula de abajo, con miniaturas y sin ellas, contando lo que se separa del borde.
pub(super) const CON_MINIS: f32 = 164.0;
pub(super) const SIN_MINIS: f32 = 76.0;
/// La del lector, que en lugar de miniaturas puede llevar la barra.
pub(super) const CON_BARRA: f32 = 112.0;
/// Una miniatura y su hueco.
pub(super) const MINI: [f32; 2] = [52.0, 70.0];
const HUECO: f32 = 8.0;
/// La clave de la ficha de un lado.
pub(super) const FICHA_AL_LADO: &str = "ficha-visor";
/// Ancho de los paneles.
pub(super) const PANEL: f32 = 330.0;

/// La barra por la que se va de una página a otra.
pub(super) struct Barra {
    pub nombre: &'static str,
    /// Por cuál va y cuántas hay.
    pub va: usize,
    pub hay: usize,
    /// Cómo se dice: «Página 14 de 48».
    pub dicho: String,
    /// La primera está a la derecha.
    pub al_reves: bool,
    /// Va a esa. `true` cuando se suelta.
    pub ir: fn(&mut State, &mut Tx, usize, bool),
    /// El puntero está sobre esa, a esa distancia del principio; o ya no está.
    pub senalar: fn(&mut State, &mut Tx, Option<(usize, f32)>),
}

/// Cuál cae a esa distancia.
fn cual(x: f32, ancho: f32, hay: usize, al_reves: bool) -> usize {
    let parte = ((x - TIRADOR / 2.0) / (ancho - TIRADOR).max(1.0)).clamp(0.0, 1.0);
    let parte = if al_reves { 1.0 - parte } else { parte };
    (parte * hay.saturating_sub(1) as f32).round() as usize
}

pub(super) fn barra(l: &Lienzo, b: Barra, previa: Option<El>) -> El {
    let Barra {
        nombre,
        va,
        hay,
        dicho,
        al_reves,
        ir,
        senalar,
    } = b;
    let ultima = hay.saturating_sub(1);
    let parte = if ultima == 0 {
        1.0
    } else {
        va.min(ultima) as f32 / ultima as f32
    };
    let carril = |color: Color| {
        el().pin(
            Some(TIRADOR / 2.0),
            Some((AGARRE - CARRIL) / 2.0),
            Some(TIRADOR / 2.0),
            None,
        )
        .h(CARRIL)
        .radius(CARRIL / 2.0)
        .fill(color)
        .a11y_hidden()
        .inert()
    };
    let lado = if al_reves { 1.0 } else { 0.0 };
    // El tirador va en un hueco que mide lo que falta: así su sitio es una parte del ancho.
    let donde = if al_reves { 1.0 - parte } else { parte };
    let tirador = row()
        .pin(
            Some(0.0),
            Some((AGARRE - TIRADOR) / 2.0),
            Some(TIRADOR),
            None,
        )
        .h(TIRADOR)
        .inert()
        .a11y_hidden()
        .child(el().grow(donde.max(0.0001)))
        .child(
            el().w(0.0).h(TIRADOR).child(
                el().absolute(0.0, 0.0)
                    .size(TIRADOR, TIRADOR)
                    .radius(TIRADOR / 2.0)
                    .fill(l.tk.tinta[0])
                    .shadow(
                        1.0,
                        4.0,
                        Color {
                            a: 0.45,
                            ..Color::BLACK
                        },
                    ),
            ),
        )
        .child(el().grow((1.0 - donde).max(0.0001)));
    let pieza = el()
        .key("barra-paginas")
        .role("slider")
        .label(crate::idioma::dicho(nombre))
        .range_value(va as f64 + 1.0, 1.0, hay.max(1) as f64)
        .a11y_value(dicho)
        .range_step(1.0)
        .focusable(true)
        .w_full()
        .h(AGARRE)
        .child(carril(l.tk.fill[2]))
        .child(
            carril(l.tk.accent)
                .origin(lado, 0.5)
                .live_w_frac(&rune::Live::new(parte)),
        )
        .child(tirador)
        .on_step(move |s: &mut State, pasos, tx: &mut Tx| {
            let va = (va as i64 + i64::from(pasos)).clamp(0, ultima as i64);
            ir(s, tx, va as usize, true);
        })
        .on_set_value(move |s: &mut State, valor, tx: &mut Tx| {
            ir(
                s,
                tx,
                (valor.round().max(1.0) as usize - 1).min(ultima),
                true,
            );
        })
        .on_pointer_move_local(move |s: &mut State, p: PointerEvent, tx: &mut Tx| {
            senalar(s, tx, Some((cual(p.x, p.w, hay, al_reves), p.x)));
        })
        .on_hover_change(move |s: &mut State, dentro, tx: &mut Tx| {
            if !dentro {
                senalar(s, tx, None);
            }
        })
        .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
            let toca = cual(d.x, d.w, hay, al_reves);
            ir(s, tx, toca, d.phase == Phase::Up);
            senalar(s, tx, (d.phase != Phase::Up).then_some((toca, d.x)));
            tx.instant();
        });
    el().w_full().h(AGARRE).child(pieza).children(previa)
}

/// Lo que hay donde se señala: su miniatura y su número, centrados sobre el puntero.
pub(super) fn previa(l: &Lienzo, m: &Mesa, cual: usize, x: f32, dicho: String) -> El {
    const ANCHO: f32 = 104.0;
    let mut pieza = col().w(ANCHO).gap(5.0).items_center();
    if let (Some(mini), Some([w, h])) = (m.mini(cual), m.hojas[cual].medida) {
        let k = (ANCHO / w).min(ANCHO * 1.4 / h);
        pieza = pieza.child(
            el().size(w * k, h * k)
                .radius(l.tk.r_chip)
                .clip_rounded(0.0)
                .pixels(mini)
                .border(1.0, l.tk.line[2])
                .shadow(
                    4.0,
                    14.0,
                    Color {
                        a: 0.45,
                        ..Color::BLACK
                    },
                ),
        );
    }
    el().key("previa-pagina")
        .absolute(x, 0.0)
        .size(0.0, 0.0)
        .inert()
        .a11y_hidden()
        .child(
            col()
                .pin(Some(-ANCHO / 2.0), None, None, Some(10.0))
                .w(ANCHO)
                .items_center()
                .child(pieza.child(etiqueta(l, dicho))),
        )
}

/// Un dato encima de una imagen: se lee sobre cualquier cosa.
pub(super) fn etiqueta(l: &Lienzo, dicho: String) -> El {
    text(dicho)
        .font(l.k.ty.text_small_medium)
        .font_features([(*b"tnum", 1)])
        .color(Color::WHITE)
        .px(6.0)
        .py(1.5)
        .radius(l.tk.r_chip)
        .fill(Color {
            a: 0.72,
            ..Color::BLACK
        })
}

/// La tira de miniaturas, con la que se mira en el centro.
pub(super) fn minis(
    m: &Mesa,
    l: &Lienzo,
    va: usize,
    marcadas: Vec<u32>,
    nombre: fn(usize) -> String,
    ir: fn(&mut State, &mut Tx, usize, bool),
    a_la_vista: fn(&mut State, (usize, usize)),
) -> El {
    let hay = m.hojas.len();
    let [w, h] = MINI;
    let imagenes: Vec<Option<rune::Pixels>> = {
        let (desde, hasta) = m.minis_a_la_vista.get();
        // Solo las de cerca: la tira puede tener miles.
        (0..hay)
            .map(|i| {
                (i + 40 >= desde && i <= hasta + 40)
                    .then(|| m.mini(i).cloned())
                    .flatten()
            })
            .collect()
    };
    let suyo = l.clone();
    let tira = row()
        .role("list")
        .label(t!("Miniaturas"))
        .h(h + 8.0)
        .items_center()
        .on_visible_rows_detail(move |s: &mut State, v: VisibleRows| {
            a_la_vista(s, (v.overlapping.start, v.overlapping.end));
            false
        })
        .virtual_cols(
            hay,
            w + HUECO,
            |_: &State, i| format!("mini-{i}").into(),
            move |_: &State, i| {
                let mia = i == va;
                let mut pieza = el()
                    .key(format!("mini-{i}"))
                    .role("button")
                    .label(crate::idioma::dicho(nombre(i)))
                    .size(w, h)
                    .radius(4.0)
                    .clip_rounded(0.0)
                    .fill(suyo.tk.fill[2])
                    .press_scale(0.96)
                    .on_press(move |s: &mut State, tx: &mut Tx| ir(s, tx, i, true));
                if mia {
                    pieza = pieza.current(rune::Current::True);
                }
                if let Some(imagen) = &imagenes[i] {
                    pieza = pieza.pixels_fit(imagen, rune::SurfaceFit::Fill);
                }
                pieza = pieza.child(
                    row()
                        .pin(None, None, Some(3.0), Some(3.0))
                        .inert()
                        .child(etiqueta(&suyo, (i + 1).to_string())),
                );
                if marcadas.contains(&(i as u32)) {
                    pieza = pieza.child(
                        rune::icon(&icons::lleno::MARCADOR, 14.0)
                            .color(suyo.tk.accent)
                            .absolute(3.0, 1.0)
                            .inert(),
                    );
                }
                // El canto lo lleva quien la envuelve: la miniatura recorta lo que se sale de ella.
                let mut marco = el().size(w, h).radius(4.0);
                if mia {
                    marco = marco.outline(2.0, 1.0, suyo.tk.accent);
                }
                el().size(w + HUECO, h + 8.0)
                    .center()
                    .child(marco.child(pieza))
            },
        );
    row()
        .key("tira-minis")
        .w_full()
        .min_w(0.0)
        .h(h + 8.0)
        .scroll_x()
        .scroll_edge_fade(20.0)
        .child(tira)
}

/// Lleva la tira a la que se mira, si ha cambiado. La primera vez, sin que se vea ir.
pub(super) fn centrar_minis(m: &Mesa, tx: &mut Tx, va: usize, quieto: bool) {
    if m.ventana()[0] < 1.0 {
        return;
    }
    let antes = m.mini_centrada.replace(Some(va));
    if antes == Some(va) {
        return;
    }
    let ancho = (m.ventana()[0] - 40.0).min(780.0) - 28.0;
    let paso = MINI[0] + HUECO;
    let x = ((va as f32 + 0.5) * paso - ancho / 2.0).max(0.0);
    if quieto || antes.is_none_or(|a| a.abs_diff(va) > 12) {
        tx.scroll_to_instant("tira-minis", x, 0.0);
    } else {
        tx.scroll_to("tira-minis", x, 0.0);
    }
}

/// Quita el letrero a su hora y, mientras, pide que se vuelva a mirar entonces. Dice si se ha ido.
pub(super) fn se_va(letrero: &mut Option<(String, f64)>, ahora: f64, tx: &mut Tx) -> bool {
    let Some((_, hasta)) = letrero else {
        return false;
    };
    if ahora >= *hasta {
        *letrero = None;
        return true;
    }
    tx.wake_after(std::time::Duration::from_secs_f64(*hasta - ahora + 0.02));
    false
}

/// Lo que se dice un momento: lo que acaba de cambiar con una tecla.
pub(super) fn letrero(l: &Lienzo, que: &str) -> El {
    let vidrio = &l.en_vidrio();
    row()
        .key("letrero-visor")
        .pin(Some(0.0), Some(CABECERA + 20.0), Some(0.0), None)
        .justify_center()
        .inert()
        .child(
            cristal(vidrio, row().px(14.0).py(8.0))
                .live_region(rune::LiveRegion::Polite)
                .child(
                    text(que.to_owned())
                        .font(l.k.ty.ui_medium)
                        .font_features([(*b"tnum", 1)])
                        .color(vidrio.tk.tinta[0]),
                ),
        )
}

/// Lo que se pone encima de la página entra y se va igual.
const FUNDE: Curve = Curve::tween(0.12, Easing::EASE_OUT);

/// Un panel de vidrio encima de la cápsula, a su derecha.
pub(super) fn panel(
    l: &Lienzo,
    clave: &'static str,
    nombre: &str,
    encima: f32,
    dentro: impl FnOnce(&Lienzo) -> El,
) -> El {
    let vidrio = &l.en_vidrio();
    let borde = ((l.ancho - 780.0) / 2.0).max(if l.compacto { 10.0 } else { 20.0 });
    col()
        .key(clave)
        .pin(None, None, Some(borde), Some(encima))
        .w(PANEL.min(l.ancho - 20.0))
        .max_h((l.alto - encima - CABECERA - 16.0).max(120.0))
        .transition(Transition::opacity())
        .transition_motion(FUNDE, FUNDE)
        .child(
            cristal(vidrio, col().w_full().px(16.0).py(14.0).gap(12.0))
                .role("group")
                .label(crate::idioma::dicho(nombre.to_owned()))
                // Recoge los clics para que no lleguen a la página. Aparte, y sin que nadie lo lea: el panel no se
                // pulsa, y VoiceOver diría que sí.
                .child(
                    el().absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .a11y_hidden()
                        .on_background_press(|_: &mut State| {}),
                )
                .child(dentro(vidrio)),
        )
}

/// La ficha a la derecha, de arriba abajo.
pub(super) fn ficha_al_lado(
    l: &Lienzo,
    titulo: &str,
    cerrar: fn(&mut State, &mut Tx),
    dentro: El,
) -> El {
    let vidrio = &l.en_vidrio();
    let ancho = PANEL.min(l.ancho - 20.0);
    col()
        .key(FICHA_AL_LADO)
        .pin(None, Some(CABECERA + 12.0), Some(12.0), None)
        .w(ancho)
        .transition(Transition::opacity())
        .transition_motion(FUNDE, FUNDE)
        .child(
            cristal(vidrio, col().w_full().px(16.0).pt(10.0).pb(16.0).gap(10.0))
                .role("complementary")
                .label(crate::idioma::dicho(titulo.to_owned()))
                .on_background_press(|_: &mut State| {})
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .child(
                            text(titulo.to_owned())
                                .role("heading")
                                .font(vidrio.k.ty.ui_medium)
                                .color(vidrio.tk.tinta[0])
                                .grow(1.0),
                        )
                        .child(
                            IconButton::new(&icons::QUITAR)
                                .variant(IconButtonVariant::Ghost)
                                .dice(t!("Cerrar la ficha (I)"))
                                .on_press(cerrar)
                                .build(&vidrio.k)
                                .key("cerrar-ficha-visor"),
                        ),
                )
                .child(
                    col()
                        .key("dentro-ficha-visor")
                        .w_full()
                        .max_h((l.alto - CABECERA - 190.0).max(140.0))
                        .scroll(ScrollSpec::default())
                        .gap(10.0)
                        .child(dentro),
                ),
        )
}

/// Lo que se ve al pasar de la última página: qué viene después. Nunca salta solo.
pub(super) struct Fin {
    /// Cómo se anuncia.
    pub nombre: &'static str,
    /// Mide lo que [`Fin::portada`].
    pub portada: El,
    pub titulo: String,
    pub nota: Option<String>,
    pub botones: Vec<El>,
}

impl Fin {
    /// Lo que mide su portada.
    pub fn mide(l: &Lienzo) -> [f32; 2] {
        MINI.map(|n| n * if l.compacto { 1.5 } else { 2.6 })
    }

    /// La nuestra, mientras no hay otra.
    pub fn inventada(s: &State, l: &Lienzo, obra: Obra<'_>, titulo: &str) -> El {
        portadas::portada(
            s,
            l,
            portadas::Tema::de(obra, titulo),
            Self::mide(l),
            l.tk.r_ctl,
        )
    }

    /// Un botón de los suyos. El primero va lleno.
    pub fn boton(l: &Lienzo, dicho: &'static str, lleno: bool) -> Button {
        let boton = Button::new(crate::idioma::dicho(dicho)).control_size(ControlSize::Large);
        if lleno {
            boton.skin(principal(&l.k, &l.tk))
        } else {
            boton
        }
    }

    /// Su tarjeta, sobre el mar en calma: al acabar se está otra vez en la app.
    pub fn pintar(self, s: &State, l: &Lienzo) -> El {
        let vidrio = &l.en_vidrio();
        let [ancho, alto] = Self::mide(l);
        let portada = el()
            .size(ancho, alto)
            .radius(vidrio.tk.r_ctl)
            .clip_rounded(vidrio.tk.r_ctl)
            .border(1.0, vidrio.tk.line[1])
            .a11y_hidden()
            .child(self.portada);
        let acabado = row()
            .gap(6.0)
            .items_center()
            .child(icon(&icons::HECHO, 14.0).color(vidrio.tk.ok))
            .child(
                text(t!("Has llegado al final"))
                    .font(vidrio.k.ty.text_small_medium)
                    .color(vidrio.tk.ok),
            );
        let textos = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(8.0)
            .items_start()
            .child(acabado)
            .child(
                text(self.titulo)
                    .role("heading")
                    .font(TextStyle::new(20.0, 600.0))
                    .color(vidrio.tk.tinta[0])
                    .wrap_anywhere()
                    .max_lines(3),
            )
            .children(self.nota.map(|nota| {
                text(nota)
                    .font(vidrio.k.ty.ui)
                    .color(vidrio.tk.tinta[1])
                    .wrap()
                    .max_lines(3)
            }))
            .child(row().gap(8.0).flex_wrap().mt(6.0).children(self.botones));
        let tarjeta = cristal(
            vidrio,
            row()
                .w((l.ancho - 32.0).min(560.0))
                .padding(if l.compacto { 18.0 } else { 26.0 })
                .gap(if l.compacto { 16.0 } else { 24.0 })
                .items_center(),
        )
        .role("group")
        .label(crate::idioma::dicho(self.nombre))
        .child(portada)
        .child(textos);
        el().w_full()
            .h_full()
            .fill(l.tk.bg[1])
            .child(marea_en(l, &s.oceano, Mar::Calma))
            .child(
                col()
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .pt(CABECERA)
                    .center()
                    .scroll(ScrollSpec::default())
                    .child(tarjeta),
            )
    }
}

/// Un dato de la ficha: qué es y cuánto, como en la de un libro.
pub(super) fn dato(l: &Lienzo, que: &str, cuanto: String) -> El {
    ficha_de_visor(l, que, cuanto)
        .key(format!("dato-{que}"))
        .py(0.0)
}

/// Cómo se ve pasar página. Es de quien lee, no de lo que lee: vale para todo.
pub(super) fn al_pasar<V: Visor>(l: &Lienzo, s: &State) -> El {
    let va = s.preferencias.lectura.pasar.puesto();
    let mando = tira::elegir(
        l,
        t!("Al pasar página"),
        &Pasar::NOMBRES.map(undaload_idioma::texto),
        None,
        Some(va),
        Cabida::Todo(PANEL - 32.0),
        |s, i, tx| {
            con::<V>(s, tx, |_, s, _, _| {
                crate::runtime::preferir(s, |p| p.lectura.pasar = Pasar::TODOS[i]);
            });
        },
    )
    .key("al-pasar-pagina");
    col()
        .w_full()
        .gap(5.0)
        .child(
            text(t!("Al pasar página"))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .a11y_hidden(),
        )
        .child(mando)
}

/// El kit de un regulador que se llena [`desde_el_centro`]: el suyo lo hace desde la izquierda, y a cero parecería a
/// media carga.
pub(crate) fn sin_carril(l: &Lienzo) -> Kit {
    let mut kit = Kit::clone(&l.k);
    kit.c.bg_accent = Color::TRANSPARENT;
    kit.c.layer_03 = Color::TRANSPARENT;
    kit
}

/// El carril de un regulador pequeño que va de -1 a 1: se llena del centro hacia el lado al que se mueve, con una marca
/// donde está el cero. Va debajo de él.
pub(crate) fn desde_el_centro(l: &Lienzo, valor: f32) -> El {
    /// Lo que mide el que va encima, que es el pequeño del kit.
    const ALTO: f32 = 20.0;
    let mitad = |parte: f32, desde: f32| {
        el().grow(1.0)
            .min_w(0.0)
            .h(CARRIL)
            .children((parte > 0.0).then(|| {
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h(CARRIL)
                    .radius(CARRIL / 2.0)
                    .fill(l.tk.accent)
                    .origin(desde, 0.5)
                    .live_w_frac(&rune::Live::new(parte.min(1.0)))
            }))
    };
    let centrado = |alto: f32| {
        row()
            .pin(Some(0.0), Some((ALTO - alto) / 2.0), Some(0.0), None)
            .h(alto)
    };
    el().absolute(0.0, 0.0)
        .w_full()
        .h(ALTO)
        .inert()
        .a11y_hidden()
        .child(
            centrado(CARRIL)
                .radius(CARRIL / 2.0)
                .fill(l.tk.fill[2])
                .px(TIRADOR / 2.0)
                .child(mitad(-valor, 1.0))
                .child(mitad(valor, 0.0)),
        )
        .child(
            centrado(8.0)
                .justify_center()
                .child(el().size(2.0, 8.0).radius(1.0).fill(l.tk.tinta[1])),
        )
}

/// Por dónde va lo de poner una contraseña.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Clave {
    #[default]
    PorPoner,
    /// Se ha querido abrir sin escribir nada.
    Vacia,
    NoEs,
    /// Solo en un cómic: un PDF, mientras, dice que se está abriendo.
    Probando,
}

/// Dónde escribir la contraseña de lo que se quiere leer. Lo escrito queda en `s.visor.escribe`.
pub(super) fn pedir_clave<V: Visor>(
    s: &State,
    l: &Lienzo,
    titulo: &'static str,
    va: Clave,
    dar: fn(&mut V, &mut State),
) -> El {
    let v = &l.en_vidrio();
    let campo = TextInput::new(&crate::visor::otras::este(s).escribe)
        .label(t!("Contraseña"))
        .placeholder(t!("Contraseña"))
        .width(None)
        .on_edit(crate::visor::otras::campo(s, |v| &mut v.escribe))
        .on_submit(move |s: &mut State, tx: &mut Tx| con::<V>(s, tx, |v, s, _, _| dar(v, s)))
        .build(&v.k)
        .key("clave-de-lectura");
    let aviso = |dicho: &'static str| text(dicho).role("alert").font(v.k.ty.ui).color(v.tk.bad);
    let caja = col()
        .w((l.ancho - 32.0).min(360.0))
        .px(26.0)
        .py(26.0)
        .gap(14.0)
        .child(
            text(titulo)
                .role("heading")
                .font(v.k.ty.body_medium)
                .color(v.tk.tinta[0]),
        )
        .child(campo)
        .children(match va {
            Clave::PorPoner => None,
            Clave::Vacia => Some(aviso(t!("Escribe la contraseña"))),
            Clave::NoEs => Some(aviso(t!("Esa no es"))),
            Clave::Probando => Some(haciendo(v, t!("Probándola"))),
        })
        .child(
            row().child(
                Button::new(t!("Abrir"))
                    .skin(principal(&v.k, &v.tk))
                    .control_size(ControlSize::Large)
                    .disabled(va == Clave::Probando)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        con::<V>(s, tx, |v, s, _, _| dar(v, s));
                    })
                    .build(&v.k)
                    .key("dar-clave"),
            ),
        );
    let dentro = col()
        .key("con-clave")
        .w_full()
        .h_full()
        .center()
        .child(cristal(v, caja));
    sobre_el_agua(s, l, dentro)
}

/// Un ajuste que se sube y se baja, con el cero en medio.
pub(super) fn regulador(
    l: &Lienzo,
    clave: &'static str,
    nombre: &'static str,
    valor: f32,
    cambiar: fn(&mut State, &mut Tx, f32),
) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            text(nombre)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .w(l.k.text_size(72.0))
                .a11y_hidden(),
        )
        .child(
            el().grow(1.0)
                .min_w(0.0)
                .child(desde_el_centro(l, valor))
                .child(
                    Slider::new(clave, valor)
                        .control_size(ControlSize::Small)
                        .range(-1.0..=1.0)
                        .keyboard_step(0.05)
                        .label(crate::idioma::dicho(nombre))
                        .hide_label()
                        .value_text(format!("{:+.0}", valor * 100.0))
                        .on_change_tx(move |s: &mut State, valor: f32, _, tx: &mut Tx| {
                            // Cerca del cero se queda en él: es como estaba hecho.
                            cambiar(s, tx, if valor.abs() < 0.04 { 0.0 } else { valor });
                        })
                        .build(&sin_carril(l))
                        .w_full(),
                ),
        )
        .child(
            text(format!("{:+.0}", valor * 100.0).replace("+0", "0"))
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[1])
                .align(Align::End)
                .w(l.k.text_size(28.0))
                .a11y_hidden(),
        )
}

/// Un ajuste de sí o no.
pub(super) fn interruptor(
    l: &Lienzo,
    clave: &'static str,
    nombre: &'static str,
    puesto: bool,
    cambiar: fn(&mut State, &mut Tx),
) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            text(nombre)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .grow(1.0)
                .a11y_hidden(),
        )
        .child(
            Switch::new(puesto)
                .flat()
                .track_on_color(l.tk.accent_fill)
                .on_toggle_tx(cambiar)
                .build(&l.k)
                .min_h(DIANA)
                .label(crate::idioma::dicho(nombre))
                .key(clave),
        )
}

pub(super) fn boton(icono: &'static rune::Icon, nombre: impl Into<String>) -> IconButton {
    IconButton::new(icono)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .dice(nombre)
}

/// Entrar y salir de pantalla completa.
pub(super) fn pantalla_completa(s: &State, l: &Lienzo) -> El {
    let (icono, nombre) = if super::otras::este(s).entero.get() {
        (&icons::REDUCIR, t!("Salir de pantalla completa (F)"))
    } else {
        (&icons::AMPLIAR, t!("Pantalla completa (F)"))
    };
    boton(icono, nombre)
        .on_press(super::alternar_entera)
        .build(&l.k)
        .key("pantalla-completa-visor")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_barra_senala_la_que_toca_en_los_dos_sentidos() {
        assert_eq!(cual(0.0, 500.0, 48, false), 0);
        assert_eq!(cual(500.0, 500.0, 48, false), 47);
        assert_eq!(cual(0.0, 500.0, 48, true), 47);
        assert_eq!(cual(250.0, 500.0, 49, true), 24);
        assert_eq!(cual(9.0, 1.0, 1, false), 0);
    }
}
