//! El vídeo en su ventana pequeña: la imagen entera y, al pasar el puntero, tres botones de vidrio.
//! Se arrastra desde cualquier sitio que no sea un botón.

use crate::idioma::text;
use rune::{Align, Color, Cx, Drag, El, Icon, Phase, SurfaceFit, Tx, col, el, icon, row};
use rune_kit::{Button, ControlSize, IconButton, IconButtonVariant};

use super::Lienzo;
use super::marea::olita;
use super::vidrio::de_vidrio;
use crate::icons;
use crate::reproduccion::{self, Fase, Viendo};
use crate::state::State;

/// Botones de las esquinas.
const PEQUENO: f32 = 30.0;
/// El de pausa, que es el que se busca sin mirar.
const GRANDE: f32 = 46.0;
const BORDE: f32 = 10.0;
/// Alto en el que se puede señalar y pulsar la raya.
const AGARRE: f32 = 16.0;
/// Parte del botón que ocupa su dibujo.
const DIBUJO: f32 = 0.52;

pub fn ver(s: &State, cx: &mut Cx<State>) -> El {
    let fondo = col().w_full().h_full().fill(Color::BLACK);
    let (Some(v), Some(f)) = (&s.viendo, &s.flotante) else {
        return fondo;
    };
    // La que se está cerrando no enseña lo de la nueva.
    if cx.window_key() != Some(f.clave()) {
        return fondo;
    }
    cx.web_focus();
    let l = Lienzo::suelto(s, cx, reproduccion::FLOTANTE_MINIMO).en_vidrio();
    super::piezas::foco_y_ayudas(cx, &l.k, &l.tk);
    let visible = if f.controles { 1.0 } else { 0.0 };
    let negro = |a: f32| Color { a, ..Color::BLACK };
    fondo
        .key("flotante")
        .role("group")
        .label(crate::idioma::dicho(tf!("Vídeo flotante: {}", v.titulo)))
        .window_drag_only()
        .on_hover_change(|s: &mut State, dentro, tx: &mut Tx| {
            reproduccion::apuntar_a(s, dentro);
            tx.request_poll();
        })
        .on_pointer_move_local(|s: &mut State, _, tx: &mut Tx| {
            if let Some(f) = &s.flotante {
                f.movido.set(true);
                if f.controles {
                    tx.live_only();
                } else {
                    tx.request_poll();
                }
            }
        })
        .on_drop_files(|s: &mut State, rutas: &[std::path::PathBuf], _: &mut Tx| {
            reproduccion::ajenos::soltar_fuera(s, rutas);
        })
        .child(imagen(v))
        .child(
            el().key("velo")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .inert()
                .opacity(visible)
                .fill(negro(0.28)),
        )
        .children(estado(&l, v))
        .children(mandos(&l, v, visible))
        .child(super::reproductor::apagable(v, progreso(&l, v), visible))
}

fn imagen(v: &Viendo) -> El {
    let hueco = el()
        .key("imagen")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert()
        .on_layout(|s: &mut State, [_, _, ancho, alto]: [f32; 4]| {
            if let Some(v) = &s.viendo {
                v.hueco.set([ancho, alto]);
            }
        });
    super::imagen::poner(hueco, v)
}

/// Un botón redondo de vidrio.
fn redondo(l: &Lienzo, lado: f32, icono: &'static Icon, nombre: &str) -> (El, IconButton) {
    let boton = IconButton::from_el_with(move |tinta| icon(icono, lado * DIBUJO).color(tinta))
        .variant(IconButtonVariant::Ghost)
        .size_px(lado, lado)
        .label(crate::idioma::dicho(nombre));
    (de_vidrio(l, lado / 2.0, el().size(lado, lado)), boton)
}

fn mandos(l: &Lienzo, v: &Viendo, visible: f32) -> Vec<El> {
    let esquina = |clave: &'static str, icono, nombre: &str, hacer: fn(&mut State)| {
        let (caja, boton) = redondo(l, PEQUENO, icono, nombre);
        let caja = caja.child(boton.on_press(hacer).build(&l.k).key(clave));
        super::reproductor::apagable(v, caja.key(format!("caja-{clave}")), visible)
    };
    let mut piezas = vec![
        esquina(
            "cerrar-flotante",
            &icons::QUITAR,
            t!("Dejar de ver"),
            reproduccion::cerrar,
        )
        .pin(Some(BORDE), Some(BORDE), None, None),
        esquina(
            "devolver",
            &icons::DEVOLVER,
            t!("Volver a la ventana (P)"),
            reproduccion::volver,
        )
        .pin(None, Some(BORDE), Some(BORDE), None),
    ];
    let central = |clave: &'static str, icono, nombre: &str, hacer: fn(&mut State)| {
        let (caja, boton) = redondo(l, GRANDE, icono, nombre);
        let caja = caja.child(boton.on_press(hacer).build(&l.k).key(clave));
        super::reproductor::apagable(v, caja.key(format!("caja-{clave}")), visible)
    };
    let mut centro = row().gap(10.0).items_center();
    match &v.fase {
        Fase::Abierto => {
            let (icono, nombre) = if v.parado() {
                (&icons::SEGUIR, t!("Seguir (espacio)"))
            } else {
                (&icons::PAUSAR, t!("Pausar (espacio)"))
            };
            centro = centro.child(central(
                "pausa-flotante",
                icono,
                nombre,
                reproduccion::alternar_pausa,
            ));
            if let Some(siguiente) = v.siguiente.as_ref().filter(|_| v.acabado) {
                centro = centro.child(central(
                    "siguiente-flotante",
                    &icons::SIGUIENTE,
                    &tf!("Ver el siguiente (N): {}", siguiente.titulo),
                    reproduccion::ver_siguiente,
                ));
            }
        }
        // El motivo y su botón ocupan el centro.
        _ => return piezas,
    }
    piezas.push(
        row()
            .key("centro-flotante")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .child(centro),
    );
    piezas
}

/// Lo que hay que saber aunque no se tenga el puntero encima.
fn estado(l: &Lienzo, v: &Viendo) -> Option<El> {
    let pastilla = |dentro: El, lee: rune::LiveRegion| {
        row()
            .key("estado-flotante")
            .pin(Some(BORDE), None, Some(BORDE), Some(BORDE + 6.0))
            .justify_center()
            .inert()
            .child(
                de_vidrio(l, 14.0, dentro.px(10.0).py(5.0).gap(8.0).items_center())
                    .live_region(lee),
            )
    };
    let frase = |que: &str| {
        text(que.to_owned())
            .font(l.k.ty.text_small)
            .font_features([(*b"tnum", 1)])
            .color(l.tk.tinta[0])
            .truncate()
    };
    if let Fase::Fallo(motivo) = &v.fase {
        return Some(
            col()
                .key("fallo-flotante")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .px(16.0)
                .pt(PEQUENO)
                .gap(6.0)
                .center()
                .child(icon(&icons::ALERTA, 20.0).color(l.tk.warn))
                .child(
                    text(motivo.clone())
                        .role("alert")
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[0])
                        .align(Align::Center)
                        .wrap_anywhere()
                        .max_lines(3),
                )
                .children((!undaload_engines::video::ya_no_esta(motivo)).then(|| {
                    Button::new(t!("Reintentar"))
                        .control_size(ControlSize::Small)
                        .on_press(reproduccion::reintentar)
                        .build(&l.k)
                        .key("reintentar-flotante")
                        .mt(4.0)
                })),
        );
    }
    let hacia = v.espera_a_que_llegue();
    let espera = v.fase != Fase::Abierto || v.esperando || hacia.is_some();
    if espera {
        let que = match v.fase {
            Fase::Abierto if hacia.is_some() => t!("Llegando a donde ibas"),
            Fase::Abierto => t!("Esperando a que se descargue"),
            // Aquí no cabe decir más.
            Fase::Revisando(_) | Fase::Instalando => t!("Preparando por primera vez"),
            _ => t!("Abriendo"),
        };
        return Some(pastilla(
            row().child(olita(l)).child(frase(que)),
            rune::LiveRegion::Polite,
        ));
    }
    // A VoiceOver se lo cuenta el latido.
    v.letrero()
        .map(|que| pastilla(row().child(frase(que)), rune::LiveRegion::Off))
}

/// Por dónde va, sin poder tocarlo: aquí una barra tan corta no afina.
fn progreso(l: &Lienzo, v: &Viendo) -> El {
    let tira = |color: Color| {
        el().pin(Some(0.0), None, Some(0.0), Some(0.0))
            .h(3.0)
            .fill(color)
    };
    let dura = v.duracion.unwrap_or(0.0);
    let en = move |x: f32, ancho: f32| f64::from((x / ancho.max(1.0)).clamp(0.0, 1.0)) * dura;
    // Sin salirse por los lados: la ventana corta lo que asome.
    let medio =
        reproduccion::previa::medida(v.proporcion_util().into())[0] * cabe(l, v) / 2.0 + 6.0;
    let mut barra = el()
        .key("progreso-flotante")
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .h(AGARRE)
        .on_layout_tx(|s: &mut State, [_, arriba, ..]: [f32; 4], tx: &mut Tx| {
            if let Some(v) = &s.viendo {
                v.medir_controles(arriba);
            }
            tx.request_poll();
            tx.live_only();
        });
    if dura > 0.0 && v.fase == Fase::Abierto {
        barra = barra
            .role("slider")
            .label(t!("Por dónde va"))
            .range_value(v.ahora(), 0.0, dura)
            .live_range_value(&v.segundo)
            .range_step(10.0)
            .on_step(|s: &mut State, pasos, _| {
                let paso = reproduccion::salto(s);
                reproduccion::saltar(s, f64::from(pasos) * paso);
            })
            .on_set_value(|s: &mut State, valor, _| reproduccion::ir_a(s, valor, true))
            .on_pointer_move_local(move |s: &mut State, p: rune::PointerEvent, tx: &mut Tx| {
                if let Some(f) = &s.flotante {
                    f.movido.set(true);
                }
                let x = p.x.clamp(medio, (p.w - medio).max(medio));
                reproduccion::previa::senalar(s, Some(en(p.x, p.w)), x, tx);
            })
            .on_hover_change(|s: &mut State, dentro, tx: &mut Tx| {
                if !dentro {
                    reproduccion::previa::senalar(s, None, 0.0, tx);
                }
            })
            .on_drag(move |s: &mut State, d: &mut Drag, _: &mut Tx| {
                let ancho = s.viendo.as_ref().map_or(1.0, |v| v.hueco.get()[0]);
                if !reproduccion::sigue_apretada(s, d.phase == Phase::Down) {
                    return;
                }
                if d.phase == Phase::Up && !d.cancelled() {
                    reproduccion::arrastrar(s, en(d.x, ancho), true);
                } else if d.phase == Phase::Up {
                    let sigue = s.viendo.as_ref().map_or(0.0, Viendo::segundo_de_verdad);
                    reproduccion::arrastrar(s, sigue, true);
                } else {
                    reproduccion::arrastrar(s, en(d.x, ancho), false);
                }
            });
    } else {
        barra = barra.inert().a11y_hidden();
    }
    barra
        .children(previa(l, v))
        .child(tira(Color {
            a: 0.28,
            ..Color::WHITE
        }))
        .child(tira(l.tk.accent).origin(0.0, 0.5).live_w_frac(&v.visto))
}

/// En una ventana pequeña, como mucho la mitad: lo que se está viendo tiene que seguir viéndose.
fn cabe(l: &Lienzo, v: &Viendo) -> f32 {
    let [ancho, alto] = reproduccion::previa::medida(v.proporcion_util().into());
    ((l.ancho * 0.5) / ancho)
        .min((l.alto * 0.45) / alto)
        .min(1.0)
}

/// El fotograma de donde se señala, dentro de la ventana: aquí no cabe encima de ella.
fn previa(l: &Lienzo, v: &Viendo) -> Option<El> {
    let p = &v.previa;
    p.senalado?;
    let [ancho, alto] = reproduccion::previa::medida(v.proporcion_util().into());
    let cabe = cabe(l, v);
    let (ancho, alto) = (ancho * cabe, alto * cabe);
    let imagen = p.imagen().map(|imagen| {
        el().key("previa-imagen")
            .w(ancho)
            .h(alto)
            .radius(6.0)
            .fill(Color::BLACK)
            .border(
                1.0,
                Color {
                    a: 0.35,
                    ..Color::WHITE
                },
            )
            .native_surface(imagen, SurfaceFit::Fit)
    });
    let reloj = text(p.reloj.get().to_string())
        .live_text(&p.reloj)
        .font(l.k.ty.text_small_medium)
        .font_features([(*b"tnum", 1)])
        .color(Color::WHITE)
        .align(Align::Center)
        .px(6.0)
        .min_w(44.0)
        .radius(5.0)
        .fill(Color {
            a: 0.72,
            ..Color::BLACK
        });
    Some(
        col()
            .key("previa")
            .pin(Some(-ancho / 2.0), None, None, Some(AGARRE + 2.0))
            .live_offset(&p.donde)
            .w(ancho)
            .gap(3.0)
            .items_center()
            .inert()
            .a11y_hidden()
            .children(imagen)
            .child(reloj),
    )
}
