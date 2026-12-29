//! Un vídeo en su propia ventana: la imagen y, al mover el puntero, una barra con lo justo. Lo demás está en
//! el botón derecho y en las teclas de siempre.

use crate::idioma::text;
use rune::{Align, Color, Cx, Drag, El, Phase, Tx, col, el, row};
use rune_kit::{Button, ControlSize, IconButton, IconButtonVariant};
use undaload_reproductor::Tipo;

use super::Lienzo;
use super::marea::olita;
use super::vidrio::de_vidrio;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::reproduccion::{self, Fase, Viendo, otras, rueda};
use crate::state::State;
use crate::vista::piezas::Dice as _;

/// Alto en el que se puede agarrar la barra de tiempo.
const AGARRE: f32 = 22.0;
const CARRIL: f32 = 4.0;
/// Lo menos que mide la barra de tiempo al lado de los botones: con menos, en ella no se acierta y va encima, a lo ancho.
const TIEMPO: f32 = 120.0;
/// Lo que separa los mandos.
const HUECO: f32 = 8.0;

pub fn ver(s: &State, cx: &mut Cx<State>) -> El {
    let fondo = col().w_full().h_full().fill(Color::BLACK);
    let Some(o) = cx.window_key().and_then(|c| otras::de_clave(s, c)) else {
        return fondo;
    };
    let Some(v) = o.viendo() else { return fondo };
    v.entera.set(cx.is_full_screen());
    cx.web_focus();
    let l = Lienzo::suelto(s, cx, otras::MINIMO).en_vidrio();
    super::piezas::foco_y_ayudas(cx, &l.k, &l.tk);
    let clave = o.clave().to_owned();
    let visible = if o.controles { 1.0 } else { 0.0 };
    let al_mover = clave.clone();
    fondo
        .key("otra-ventana")
        .role("group")
        .label(crate::idioma::dicho(tf!("Vídeo: {}", v.titulo)))
        .on_pointer_move_local(move |s: &mut State, _, tx: &mut Tx| {
            if let Some(o) = otras::de_clave(s, &al_mover) {
                o.movido.set(true);
                if o.controles {
                    tx.live_only();
                } else {
                    tx.request_poll();
                }
            }
        })
        .on_drop_files({
            let clave = clave.clone();
            move |s: &mut State, rutas: &[std::path::PathBuf], _: &mut Tx| {
                otras::con(s, &clave, |s| {
                    crate::reproduccion::ajenos::soltar_fuera(s, rutas)
                });
            }
        })
        .child(imagen(&clave, v))
        .children(estado(&l, v, &clave))
        .children(
            (v.fase == Fase::Abierto)
                .then(|| super::reproductor::apagable(v, barra(s, &l, v, &clave), visible)),
        )
}

/// Hace algo con el vídeo de esta ventana.
fn hacer(clave: &str, que: impl Fn(&mut State) + 'static) -> impl Fn(&mut State) + 'static {
    let clave = clave.to_owned();
    move |s: &mut State| {
        otras::con(s, &clave, &que);
    }
}

fn imagen(clave: &str, v: &Viendo) -> El {
    let (medir, menu, gira, grande) = (
        clave.to_owned(),
        clave.to_owned(),
        clave.to_owned(),
        clave.to_owned(),
    );
    let hueco = el()
        .key("imagen")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .label(crate::idioma::dicho(if v.pausa {
            t!("Seguir"; "lo que está parado")
        } else {
            t!("Pausar")
        }))
        .on_layout(move |s: &mut State, [_, _, ancho, alto]: [f32; 4]| {
            if let Some(v) = otras::de_clave(s, &medir).and_then(|o| o.viendo()) {
                v.hueco.set([ancho, alto]);
            }
        })
        .on_background_press(hacer(clave, reproduccion::alternar_pausa))
        .on_double_press(move |s: &mut State, tx: &mut Tx| {
            otras::con(s, &grande, |s| reproduccion::alternar_pantalla(s, tx));
        })
        .on_secondary_press(move |s: &mut State, p: rune::PointerPress, tx: &mut Tx| {
            let clave = menu.clone();
            let suya = otras::con(s, &clave, |s| menus::hoja(s, &Sobre::Cine));
            let Some(suya) = suya else { return };
            menus::abrir_hoja(s, suya, (p.x, p.y), tx, move |s: &mut State, orden, tx| {
                otras::con(s, &clave, |s| menus::hacer(s, &Sobre::Cine, orden, tx));
            });
        })
        .on_wheel(move |s: &mut State, ev, tx: &mut Tx| {
            otras::con(s, &gira, |s| rueda::mover(s, ev, tx)).unwrap_or_default()
        });
    super::imagen::poner(hueco, v)
}

fn barra(s: &State, l: &Lienzo, v: &Viendo, clave: &str) -> El {
    let boton = |icono, nombre: &str, suya: &'static str, que: fn(&mut State)| {
        IconButton::new(icono)
            .variant(IconButtonVariant::Ghost)
            .dice(nombre)
            .on_press(hacer(clave, que))
            .build(&l.k)
            .key(suya)
    };
    // Uno que se pone y se quita.
    let de_dos = |icono, nombre: &str, suya: &'static str, puesto: bool, que: fn(&mut State)| {
        IconButton::new(icono)
            .variant(IconButtonVariant::Ghost)
            .dice(nombre)
            .pressed(puesto)
            .on_press(hacer(clave, que))
            .build(&l.k)
            .key(suya)
    };
    let (icono, nombre) = if v.parado() {
        (&icons::SEGUIR, t!("Seguir (espacio)"))
    } else {
        (&icons::PAUSAR, t!("Pausar (espacio)"))
    };
    let (sonido, callar) = if v.silencio {
        (&icons::SILENCIO, t!("Devolver el sonido (M)"))
    } else {
        (&icons::VOLUMEN, t!("Quitar el sonido (M)"))
    };
    // Vale para todas las ventanas, así que no hace falta decir cuál es esta.
    let dura = s.preferencias.dice_lo_que_dura;
    v.decir_lo_que_dura(dura);
    let hora = |reloj: &rune::LiveText| {
        text(reloj.get().to_string())
            .live_text(reloj)
            .font(l.k.ty.text_small)
            .font_features([(*b"tnum", 1)])
            .color(l.tk.tinta[1])
    };
    let pausa = boton(icono, nombre, "pausa-otra", reproduccion::alternar_pausa);
    let mut botones = vec![boton(
        sonido,
        callar,
        "silencio-otra",
        reproduccion::alternar_silencio,
    )];
    // Al lado del sonido y de un toque, como en la ventana de la app.
    if v.se_puede_describir() {
        let puesta = v.descrito();
        let nombre = if puesta {
            t!("Quitar la audiodescripción (D)")
        } else {
            t!("Poner la audiodescripción (D)")
        };
        botones.push(de_dos(
            &icons::AUDIODESCRIPCION,
            nombre,
            "descripcion-otra",
            puesta,
            reproduccion::alternar_descripcion,
        ));
    }
    if v.de(Tipo::Subtitulos).count() > 0 {
        let puestos = v.con_enteros();
        let nombre = if puestos {
            t!("Quitar los subtítulos (U)")
        } else {
            t!("Poner los subtítulos (U)")
        };
        botones.push(de_dos(
            &icons::SUBTITULOS,
            nombre,
            "subtitulos-otra",
            puestos,
            reproduccion::alternar_subtitulos,
        ));
    }
    if let Some(siguiente) = &v.siguiente {
        botones.push(boton(
            &icons::SIGUIENTE,
            &tf!("Ver el siguiente (N): {}", siguiente.titulo),
            "siguiente-otra",
            reproduccion::ver_siguiente,
        ));
    }
    let grande = clave.to_owned();
    botones.push(
        if v.entera.get() {
            IconButton::new(&icons::REDUCIR).label(t!("Salir de pantalla completa (F)"))
        } else {
            IconButton::new(&icons::AMPLIAR).dice(t!("Pantalla completa (F)"))
        }
        .variant(IconButtonVariant::Ghost)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            otras::con(s, &grande, |s| reproduccion::alternar_pantalla(s, tx));
        })
        .build(&l.k)
        .key("pantalla-otra"),
    );
    let dos_filas = en_dos_filas(l.ancho, botones.len() + 1, l.k.text_scale());
    // El ancho lo pone la barra, sujeta a los dos lados de la ventana: con el suyo entero se saldría.
    let fila = || row().gap(HUECO).items_center();
    let queda_o_dura = super::reproductor::lo_que_queda(l, dura, hora(&v.reloj[1]));
    let pieza = if dos_filas {
        col()
            .child(
                fila()
                    .w_full()
                    .child(hora(&v.reloj[0]))
                    .child(tiempo(l, v, clave))
                    .child(queda_o_dura),
            )
            .child(
                fila()
                    .w_full()
                    .child(pausa)
                    .child(el().grow(1.0))
                    .children(botones),
            )
    } else {
        fila()
            .child(pausa)
            .child(hora(&v.reloj[0]))
            .child(tiempo(l, v, clave))
            .child(queda_o_dura)
            .children(botones)
    };
    let al_medir = clave.to_owned();
    de_vidrio(l, 14.0, pieza.px(8.0).py(4.0))
        .key("barra-otra")
        .role("toolbar")
        .label(t!("Controles del vídeo"))
        .on_layout_tx(
            move |s: &mut State, [_, arriba, ..]: [f32; 4], tx: &mut Tx| {
                if let Some(v) = otras::de_clave(s, &al_medir).and_then(|o| o.viendo()) {
                    v.medir_controles(arriba);
                }
                tx.request_poll();
                tx.live_only();
            },
        )
        .pin(Some(10.0), None, Some(10.0), Some(10.0))
        .on_background_press(|_: &mut State| {})
}

/// ¿Deja la fila de los botones demasiado corta la barra de tiempo? Cuenta lo que miden ellos y los dos relojes.
fn en_dos_filas(ancho: f32, botones: usize, letra: f32) -> bool {
    let boton = 24.0 + (letra - 1.0).max(0.0) * 16.0 + HUECO;
    let relojes = 2.0 * (48.0 * letra + HUECO);
    ancho - 36.0 - botones as f32 * boton - relojes < TIEMPO
}

fn tiempo(l: &Lienzo, v: &Viendo, clave: &str) -> El {
    let dura = v.duracion.unwrap_or(0.0);
    let en = move |x: f32, ancho: f32| f64::from((x / ancho.max(1.0)).clamp(0.0, 1.0)) * dura;
    let carril = |color: Color| {
        el().pin(Some(0.0), Some((AGARRE - CARRIL) / 2.0), Some(0.0), None)
            .h(CARRIL)
            .radius(CARRIL / 2.0)
            .fill(color)
            .a11y_hidden()
            .inert()
    };
    let (al_medir, al_mover, al_pasar, al_poner) = (
        clave.to_owned(),
        clave.to_owned(),
        clave.to_owned(),
        clave.to_owned(),
    );
    let mut barra = el()
        .key("tiempo-otra")
        .role("slider")
        .label(t!("Por dónde va"))
        .range_value(v.ahora(), 0.0, dura.max(1e-6))
        .live_range_value(&v.segundo)
        .range_step(10.0)
        .focusable(true)
        .h(AGARRE)
        .grow(1.0)
        .min_w(0.0)
        .on_layout(move |s: &mut State, [_, _, ancho, _]: [f32; 4]| {
            if let Some(v) = otras::de_clave(s, &al_medir).and_then(|o| o.viendo()) {
                v.barra.set(ancho);
            }
        })
        .child(carril(l.tk.fill[2]))
        .child(carril(l.tk.accent).origin(0.0, 0.5).live_w_frac(&v.visto));
    if dura > 0.0 {
        barra = barra
            .on_step(move |s: &mut State, pasos, _| {
                otras::con(s, &al_pasar, |s| {
                    let paso = reproduccion::salto(s);
                    reproduccion::saltar(s, f64::from(pasos) * paso);
                });
            })
            .on_set_value(move |s: &mut State, valor, _| {
                otras::con(s, &al_poner, |s| reproduccion::ir_a(s, valor, true));
            })
            .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
                let suelta = d.phase == Phase::Up;
                otras::con(s, &al_mover, |s| {
                    if !reproduccion::sigue_apretada(s, d.phase == Phase::Down) {
                        return;
                    }
                    let v = s.viendo.as_ref();
                    let ancho = v.map_or(1.0, |v| v.barra.get());
                    let destino = if suelta && d.cancelled() {
                        v.map_or(0.0, Viendo::segundo_de_verdad)
                    } else {
                        en(d.x, ancho)
                    };
                    reproduccion::arrastrar(s, destino, suelta);
                });
                tx.instant();
            });
    }
    barra
}

/// Lo que hay que saber: que se está abriendo, lo que acaba de cambiar, o por qué no se puede ver.
fn estado(l: &Lienzo, v: &Viendo, clave: &str) -> Option<El> {
    let frase = |que: String| {
        text(que)
            .font(l.k.ty.ui)
            .font_features([(*b"tnum", 1)])
            .color(l.tk.tinta[0])
            .align(Align::Center)
            .wrap()
            .shrink()
    };
    let pastilla = |dentro: El, lee: rune::LiveRegion| {
        row()
            .key("estado-otra")
            .pin(Some(16.0), Some(16.0), Some(16.0), None)
            .justify_center()
            .inert()
            .child(
                de_vidrio(l, 14.0, dentro.px(12.0).py(7.0).gap(10.0).items_center())
                    .live_region(lee),
            )
    };
    if let Fase::Fallo(motivo) = &v.fase {
        return Some(
            col()
                .key("fallo-otra")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .px(20.0)
                .gap(12.0)
                .center()
                .child(frase(motivo.clone()).role("alert"))
                .children((!undaload_engines::video::ya_no_esta(motivo)).then(|| {
                    Button::new(t!("Reintentar"))
                        .control_size(ControlSize::Regular)
                        .on_press(hacer(clave, reproduccion::reintentar))
                        .build(&l.k)
                        .key("reintentar-otra")
                })),
        );
    }
    if v.fase != Fase::Abierto || v.esperando {
        let que = if v.fase == Fase::Abierto {
            t!("Esperando a que se descargue esta parte")
        } else {
            t!("Abriendo")
        };
        return Some(pastilla(
            row().child(olita(l)).child(frase(que.to_owned())),
            rune::LiveRegion::Polite,
        ));
    }
    // A VoiceOver se lo cuenta el latido.
    v.letrero()
        .map(|que| pastilla(row().child(frase(que.to_owned())), rune::LiveRegion::Off))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// En la ventana de siempre va todo en una fila; en la más estrecha, o con la letra grande, la barra de tiempo se
    /// queda con la suya y los botones, todos, caben en la otra.
    #[test]
    fn la_barra_de_tiempo_siempre_se_puede_agarrar() {
        assert!(!en_dos_filas(720.0, 6, 1.0));
        assert!(!en_dos_filas(720.0, 6, 1.5));
        for letra in [1.0, 1.5] {
            assert!(en_dos_filas(otras::MINIMO.0, 6, letra));
            let botones = 6.0 * (24.0 + (letra - 1.0) * 16.0 + HUECO);
            assert!(botones < otras::MINIMO.0 - 36.0, "{letra}");
        }
    }

    /// La barra se queda dentro de su ventana, con lo que lleva: una vez se salía diez puntos por la derecha.
    #[test]
    fn la_barra_no_se_sale_de_su_ventana() {
        fn sola(s: &State, cx: &mut Cx<State>) -> El {
            let fondo = col().w_full().h_full();
            let Some((o, v)) = s.cine.otras.first().and_then(|o| Some((o, o.viendo()?))) else {
                return fondo;
            };
            let l = Lienzo::suelto(s, cx, otras::MINIMO).en_vidrio();
            fondo.child(barra(s, &l, v, o.clave()))
        }
        for ventana in [otras::MINIMO, (720.0, 405.0)] {
            for letra in [1.0, 1.5] {
                let mut spec = crate::app_spec_aislada();
                spec.view = sola;
                let mut rt =
                    rune::App::new(spec).headless_runtime(ventana, rune::Env::new(true, 1.0));
                rt.set_system_text_scale(letra);
                let (_, preparar) = crate::escenas::ESCENAS
                    .iter()
                    .find(|(n, _)| *n == "cine-otra")
                    .expect("escena");
                preparar(&mut rt.state);
                rt.frame(0.0);
                rt.settle_all();
                let elementos = rt.elements();
                let dentro = elementos.iter().filter(|e| e.path.contains("barra-otra"));
                let mut cuantos = 0;
                for e in dentro {
                    let [x, y, ancho, alto] = e.rect;
                    cuantos += 1;
                    assert!(
                        x >= -0.5
                            && y >= -0.5
                            && x + ancho <= ventana.0 + 0.5
                            && y + alto <= ventana.1 + 0.5,
                        "{ventana:?} a {letra}: {:?} en {:?}",
                        e.key,
                        e.rect
                    );
                }
                assert!(cuantos > 4, "la barra está");
            }
        }
    }
}
