//! «Continuar viendo» en la portada: una tira de imágenes con lo que se dejó a medias. Cada una es un
//! solo botón que sigue donde se estaba; sin imagen, lleva una portada tramada.

use crate::idioma::text;
use rune::{
    Color, El, Key, KeyEvent, ScrollPos, ScrollSnapAlign, ScrollSnapType, Spring, SurfaceFit, Tx,
    col, el, icon, row,
};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant};

use super::piezas::grupo;
use super::portadas;
use super::portadas::DeContinuar;
use super::{Lienzo, Turno, por_turnos};
use crate::biblioteca::acciones;
use crate::continuar::{self, Como, Que, Tarjeta};
use crate::hojear::Cual;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::state::State;
use crate::vista::piezas::Dice as _;

/// Lo menos que mide de ancho una tarjeta. Caben enteras: ninguna se queda cortada por el borde.
const ANCHO: f32 = 200.0;
const HUECO: f32 = 14.0;
/// La que se desliza.
const TIRA: &str = "continuar-tira";
/// Lo que ocupan sus dos renglones, con su aire.
const RENGLONES: f32 = 46.0;
/// Lo que crece al apuntarla: la tira le deja sitio para no cortarla.
const CRECE: f32 = 1.03;
const AIRE: f32 = 6.0;

/// La tira entera, si hay algo que continuar. `ancho` es el del buscador, para que vayan a una.
pub fn tira(s: &State, l: &Lienzo, ancho: f32) -> Option<El> {
    let cuantas = continuar::a_la_vista(s).len();
    if cuantas == 0 {
        return None;
    }
    let (caben, mide) = reparto(ancho);
    let lienzo = l.clone();
    let clave = |s: &State, i: usize| {
        continuar::a_la_vista(s)
            .get(i)
            .map(|t| continuar::clave_de(&t.obra))
            .unwrap_or_default()
    };
    let quieto = s.oceano.quieto.get();
    let fila = row().key("continuar-tarjetas").gap(HUECO).px(AIRE).py(AIRE);
    let fila = if cuantas <= continuar::TODAS_A_LA_VEZ {
        // Pocas: al quitar una se va, y las demás ocupan su sitio.
        let suyas = continuar::a_la_vista(s).into_iter();
        fila.children(suyas.map(|t| por_turnos(tarjeta(s, l, t, mide), Turno::Aparta, quieto)))
    } else {
        fila.virtual_cols(
            cuantas,
            mide,
            move |s: &State, i| clave(s, i).into(),
            move |s: &State, i| {
                continuar::a_la_vista(s).get(i).map_or_else(el, |t| {
                    por_turnos(tarjeta(s, &lienzo, t, mide), Turno::Releva, true)
                })
            },
        )
        .on_visible_rows(move |s: &mut State, visibles| {
            // Un par más a cada lado: al deslizar ya tienen su imagen.
            let visibles = visibles.start.saturating_sub(2)..visibles.end + 2;
            let cambia = s.continuar.a_la_vista != visibles;
            s.continuar.a_la_vista = visibles;
            cambia
        })
    };
    let tarjetas = row()
        .key(TIRA)
        .role("list")
        .label(t!("Continuar viendo"))
        .w_full()
        .min_w(0.0)
        .scroll_x()
        .scroll_x_wheel(true)
        .scroll_margin(AIRE)
        // Al parar, las tarjetas quedan enteras.
        .scroll_snap_type(ScrollSnapType::x_proximity())
        .scroll_padding(AIRE)
        .child(fila);
    let pieza = col()
        .key("continuar")
        .role("group")
        .label(t!("Continuar viendo"))
        .w(ancho)
        .min_w(0.0)
        .gap(4.0)
        .child(encabezado(s, l, cuantas, caben, mide))
        .child(tarjetas.h(l.k.text_size(RENGLONES) + alto(mide) + 2.0 * AIRE));
    Some(por_turnos(pieza, Turno::Releva, s.oceano.quieto.get()))
}

/// Cuántas tarjetas caben en la tira y cuánto mide cada una.
fn reparto(ancho: f32) -> (usize, f32) {
    let sitio = ancho - 2.0 * AIRE;
    let caben = (((sitio + HUECO) / (ANCHO + HUECO)).floor() as usize).max(1);
    let mide = (sitio - HUECO * (caben - 1) as f32) / caben as f32;
    (caben, mide.floor())
}

/// El alto de su imagen, de 16:9.
fn alto(ancho: f32) -> f32 {
    (ancho * 9.0 / 16.0).round()
}

/// Pasa a las anteriores o a las siguientes, de tantas en tantas como caben.
fn pasar(tx: &mut Tx, caben: usize, mide: f32, adelante: bool) {
    let una = mide + HUECO;
    let pagina = una * caben as f32;
    tx.read_scroll_offset(TIRA, move |_: &mut State, donde: Option<ScrollPos>, tx| {
        let Some(donde) = donde else { return };
        // Desde una entera, por si se está deslizando.
        let aqui = (donde.offset[0] / una).round() * una;
        let destino = aqui + if adelante { pagina } else { -pagina };
        tx.scroll_to(TIRA, destino.clamp(0.0, donde.max[0]), 0.0);
    });
}

fn encabezado(s: &State, l: &Lienzo, cuantas: usize, caben: usize, mide: f32) -> El {
    let boton = |texto: String| {
        Button::new(crate::idioma::dicho(texto))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
    };
    // Los botones de antes y los de ahora no se leen a la vez en el mismo sitio.
    let fila = |clave: &'static str| row().key(clave).w_full().h_full().gap(4.0).items_center();
    let dentro = if s.continuar.vaciando {
        let cuales = if cuantas == 1 {
            t!("¿Quitarla de aquí?").to_owned()
        } else {
            tf!("¿Quitar las {cuantas} de aquí?")
        };
        fila("continuar-se-vacia")
            .child(
                text(cuales)
                    .role("heading")
                    .font(l.k.ty.text_small_medium)
                    .color(l.tk.tinta[0])
                    .truncate()
                    .grow(1.0),
            )
            .child(
                boton(t!("No").to_owned())
                    .on_press(|s: &mut State| s.continuar.vaciando = false)
                    .build(&l.k)
                    .label(t!("No quitar nada de Continuar viendo"))
                    .key("continuar-vaciar-no"),
            )
            .child(
                boton(t!("Quitar").to_owned())
                    .on_press(|s: &mut State| {
                        s.continuar.vaciando = false;
                        continuar::vaciar(s);
                    })
                    .build(&l.k)
                    .label(t!("Quitar todo de Continuar viendo"))
                    .key("continuar-vaciar-si"),
            )
    } else {
        let flecha = |adelante: bool| {
            let (icono, dicho, clave) = if adelante {
                (
                    &icons::DESPLEGAR,
                    t!("Ver las siguientes"),
                    "continuar-siguientes",
                )
            } else {
                (
                    &icons::ANTERIOR,
                    t!("Ver las anteriores"),
                    "continuar-anteriores",
                )
            };
            IconButton::new(icono)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .dice(dicho)
                .on_press(move |_: &mut State, tx: &mut Tx| pasar(tx, caben, mide, adelante))
                .build(&l.k)
                .key(clave)
        };
        let hay_mas = cuantas > caben;
        fila("continuar-titulo")
            .child(grupo(l, t!("Continuar viendo")).truncate().grow(1.0))
            .children(hay_mas.then(|| flecha(false)))
            .children(hay_mas.then(|| flecha(true)))
            .children(
                (!s.vistos
                    .por_fecha(crate::adultos::con_lo_demas(s))
                    .is_empty())
                .then(|| {
                    boton(t!("Vistos").to_owned())
                        .on_press(|s: &mut State| {
                            acciones::cuadro(s, acciones::Cuadro::Vistos);
                        })
                        .build(&l.k)
                        .label(t!("Lo que has visto, por fechas"))
                        .key("continuar-vistos")
                }),
            )
            .child(
                boton(t!("Vaciar").to_owned())
                    .on_press(|s: &mut State| s.continuar.vaciando = true)
                    .build(&l.k)
                    .label(t!("Vaciar Continuar viendo"))
                    .key("continuar-vaciar"),
            )
    };
    el().key("continuar-encabezado")
        .w_full()
        .h(l.k.text_size(28.0))
        .px(AIRE)
        .child(por_turnos(dentro, Turno::Releva, s.oceano.quieto.get()))
}

fn tarjeta(s: &State, l: &Lienzo, t: &Tarjeta, ancho: f32) -> El {
    let obra = t.obra.clone();
    let (al_abrir, al_teclear) = (obra.clone(), obra.clone());
    let apagada = matches!(
        t.como,
        Como::Falta(_)
            | Como::Esperando
            | Como::Parada
            | Como::SinSaber
            | Como::AlTerminar(_)
            | Como::SinRed
    );
    let capitulo = t.capitulo.as_ref().map(|c| format!("{c} · "));
    let frase = format!("{}{}", capitulo.unwrap_or_default(), t.frase());
    let abriendo = s
        .continuar
        .pendiente
        .as_ref()
        .is_some_and(|p| t.sitio.as_ref() == Some(p));
    el().key(continuar::clave_de(&t.obra))
        .role("listitem")
        .on_secondary_press(menus::al_pulsar(Sobre::Continuar(t.obra.clone())))
        .w(ancho)
        .scroll_snap_align(ScrollSnapAlign::Start)
        .hover_group()
        .child(
            col()
                .key(continuar::boton_de(&t.obra))
                .role("button")
                .label(crate::idioma::dicho(t.dicha()))
                .w_full()
                .gap(7.0)
                .focusable(true)
                .press_scale(0.98)
                .on_press(move |s: &mut State| continuar::abrir(s, &al_abrir))
                .on_key(move |s: &mut State, tecla: &KeyEvent, tx: &mut Tx| {
                    match tecla.key {
                        Key::Left => continuar::mover(s, &al_teclear, -1, tx),
                        Key::Right => continuar::mover(s, &al_teclear, 1, tx),
                        Key::Backspace | Key::Delete => {
                            continuar::quitar_con_teclado(s, &al_teclear, tx);
                        }
                        _ => return false,
                    }
                    true
                })
                .child(imagen(s, l, t, ancho, apagada, abriendo))
                .child(
                    col()
                        .w_full()
                        .px(2.0)
                        .gap(1.0)
                        .child(
                            text(t.titulo.clone())
                                .font(l.k.ty.ui_medium)
                                .color(l.tk.tinta[0])
                                .truncate()
                                .help_when_truncated(t.titulo.clone()),
                        )
                        .child(
                            text(if abriendo {
                                t!("Abriendo").to_owned()
                            } else {
                                frase
                            })
                            .font(l.k.ty.text_small)
                            .font_features([(*b"tnum", 1)])
                            .color(if apagada { l.tk.warn } else { l.tk.tinta[1] })
                            .truncate(),
                        ),
                ),
        )
        .child(
            // Aparte del botón grande: uno dentro de otro no se puede alcanzar con el teclado.
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .dice_corto(
                    t!("Quitar de la lista"),
                    tf!("Quitar {} de Continuar viendo", t.titulo_entero()),
                )
                .on_press(move |s: &mut State| continuar::quitar(s, &obra))
                .build(&l.de_noche(s).k)
                .key("continuar-quitar")
                .absolute(ancho - 30.0, 6.0)
                .radius(12.0)
                .fill(NEGRO)
                .group_opacity(0.0, 1.0)
                .group_focus_within(continuar::clave_de(&t.obra)),
        )
}

/// Lo que se pone sobre una imagen para que se lea lo de encima, sea como sea.
const NEGRO: Color = Color {
    a: 0.62,
    ..Color::BLACK
};

fn imagen(s: &State, l: &Lienzo, t: &Tarjeta, ancho: f32, apagada: bool, abriendo: bool) -> El {
    let mut marco = el()
        .key("continuar-imagen")
        .w_full()
        .h(alto(ancho))
        .radius(l.tk.r_card)
        .clip_rounded(l.tk.r_card)
        .group_scale(CRECE)
        .hover_motion(Spring::new(0.3, 0.0), Spring::new(0.3, 0.0))
        .fill(Color::BLACK);
    if let Some(suya) = s.caratulas.de(&t.imagen) {
        marco = marco.child(
            el().key("continuar-foto")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .pixels_fit(suya.pixels(), SurfaceFit::Fill)
                .opacity(if apagada { 0.45 } else { 1.0 })
                .a11y_hidden()
                .inert(),
        );
    } else {
        marco = marco.child(sin_imagen(s, l, t, ancho));
    }
    let cual = Cual::Continuar(t.obra.clone());
    let hojeo = crate::hojear::se_hojea_la_tarjeta(t).then_some(cual);
    let tapada = s.hojeo.tapa(hojeo.as_ref(), "continuar");
    marco = super::hojear::sobre(s, l, marco, hojeo, "continuar", l.tk.r_card);
    if matches!(t.como, Como::Lista | Como::EnPausa | Como::Abriendo) {
        let noche = l.de_noche(s);
        let redondo = || el().size(44.0, 44.0).radius(22.0).fill(NEGRO).center();
        let signo = if abriendo {
            redondo().child(super::marea::olita(&noche))
        } else if matches!(t.que, Que::PorBajar(_)) {
            redondo().child(icon(&icons::DESCARGA, 20.0).color(Color::WHITE))
        } else {
            // El mismo de las portadas de la Biblioteca.
            let suya = crate::estampas::obra(undaload_sources::Category::Otros, &t.obra);
            el().size(portadas::BOTON, portadas::BOTON)
                .child(portadas::boton(&noche, &suya, portadas::Signo::Ver))
        };
        marco = marco.child(
            el().key("continuar-seguir")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .center()
                .inert()
                .a11y_hidden()
                .group_opacity(if abriendo { 1.0 } else { 0.0 }, 1.0)
                .child(signo),
        );
    }
    if let Some(visto) = t.visto().filter(|_| !tapada) {
        marco = marco.child(
            el().key("continuar-visto")
                .pin(Some(10.0), None, Some(10.0), Some(9.0))
                .h(4.0)
                .radius(2.0)
                .fill(NEGRO)
                .inert()
                .a11y_hidden()
                .child(
                    el().w_frac(visto.max(0.03))
                        .h_full()
                        .radius(2.0)
                        .fill(Color::WHITE),
                ),
        );
    }
    // El canto la separa del fondo aunque la imagen sea del mismo tono.
    marco.border(1.0, l.tk.line[1])
}

/// Sin carátula lleva una portada nuestra, según lo que sea. Cómo se llama lo dice su letrero, justo debajo.
fn sin_imagen(s: &State, l: &Lienzo, t: &Tarjeta, ancho: f32) -> El {
    let que = if t.de_audio {
        DeContinuar::Musica
    } else if t.capitulo.is_some() {
        DeContinuar::Serie
    } else {
        DeContinuar::Pelicula
    };
    el().key("continuar-sin-imagen")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .a11y_hidden()
        .inert()
        // Siempre de noche, como las fotos: encima van el avance y el triángulo.
        .child(portadas::de_continuar(
            s,
            &l.de_noche(s),
            que,
            &t.obra,
            [ancho, alto(ancho)],
            l.tk.r_card,
        ))
}
