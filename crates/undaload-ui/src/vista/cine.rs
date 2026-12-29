//! Lo que se abre encima de lo que se ve: cómo se leen los subtítulos, lo que viene después, a qué minuto ir y
//! los datos técnicos. Nada de esto está a la vista hasta que se pide.

use crate::idioma::text;
use rune::{Align, Color, Drag, El, Key, KeyEvent, Phase, ScrollSpec, Tx, col, el, icon, row};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Slider, TextInput,
};

use undaload_reproductor::{Aspecto, Tipo};

use super::marea::olita;
use super::piezas::{Desliza as _, cristal};
use super::{CABECERA, Lienzo};
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::reproduccion::aspecto::{
    self, ALTURAS, BORDES, COLORES, ESTILOS, FONDOS, OPACIDADES, PASO_ALTURA, PASO_OPACIDAD,
};
use crate::reproduccion::capitulos::{self, CAMPO};
use crate::reproduccion::cine::Panel;
use crate::reproduccion::detras::{self, PorVer};
use crate::reproduccion::revelado::{self, FORMAS, MEJORAS, Punto, RAYAS};
use crate::reproduccion::{self, PASO_TAMANO, TAMANOS, Viendo, ajenos, medidas, oido};
use crate::state::{Plegado, State};
use crate::visor::{desde_el_centro, sin_carril};
use crate::vista::piezas::Dice as _;
use crate::vista::tira::{self, Cabida};

/// Lo que miden los paneles de la derecha.
const ANCHO: f32 = 348.0;
/// Alto de cada fila de la lista.
const FILA: f32 = 40.0;

/// Todo lo que haya abierto. Va en `capas`, encima de los controles.
pub(super) fn encima(s: &State, l: &Lienzo, v: &Viendo, capas: &mut Vec<El>) {
    let l = &l.en_vidrio();
    if s.cine.minuto.is_some() {
        capas.push(minuto(s, l));
    }
    match s.cine.panel {
        Some(Panel::Subtitulos) => capas.push(subtitulos(s, l, v)),
        Some(Panel::Imagen) => capas.push(imagen(s, l)),
        Some(Panel::Traer) => capas.push(traer(s, l, v)),
        None => {}
    }
    if s.cine.lista {
        capas.push(lista(s, l, v));
    }
}

/// Lo que separa el borde de un panel de lo que lleva dentro.
const LADO: f32 = 16.0;
/// Dónde empiezan los paneles.
const ARRIBA: f32 = CABECERA + 14.0;
/// Lo que ocupan su cabecera y sus bordes.
const DE_PANEL: f32 = 68.0;

/// Cuánto más grande que la de siempre es la letra.
fn crece(l: &Lienzo) -> f32 {
    (l.k.text_scale() - 1.0).max(0.0)
}

/// Lo que ocupan abajo los mandos del reproductor, con lo que se separan del borde.
fn mandos(l: &Lienzo) -> f32 {
    82.0 + crece(l) * 36.0 + if l.compacto { 10.0 } else { 20.0 }
}

/// Lo que puede medir lo de dentro de un panel: acaba encima de los mandos y no los tapa, tampoco en la ventana más baja.
fn hueco_de_un_panel(l: &Lienzo) -> f32 {
    (l.alto - ARRIBA - DE_PANEL - crece(l) * 16.0 - 12.0 - mandos(l)).max(88.0)
}

fn ancho(l: &Lienzo) -> f32 {
    ANCHO.min(l.ancho - 20.0)
}

/// Lo de dentro de un panel: la cabecera, con su equis, se queda y esto se desliza si no cabe.
fn lo_de_dentro(l: &Lienzo, clave: &'static str) -> El {
    // Lo que sobresale el anillo del foco: sin sitio a los lados saldría cortado.
    const ANILLO: f32 = 3.0;
    col()
        .key(clave)
        .w(ancho(l) - 2.0 * LADO + 2.0 * ANILLO)
        .mx(-ANILLO)
        .px(ANILLO)
        .gap(12.0)
        .max_h(hueco_de_un_panel(l))
        .deslizar(l)
}

/// Una de unas pocas, a lo ancho de un panel.
fn de_un_panel(
    l: &Lienzo,
    nombre: &str,
    opciones: &[&str],
    puesta: Option<usize>,
    elegir: impl Fn(&mut State, usize, &mut Tx) + Clone + 'static,
) -> El {
    let sitio = Cabida::Todo(ancho(l) - 32.0);
    tira::elegir(l, nombre, opciones, None, puesta, sitio, elegir)
}

/// Un panel arriba a la derecha: abajo, en el centro, van los subtítulos.
fn panel(l: &Lienzo, clave: &'static str, nombre: &'static str, cerrar: fn(&mut State)) -> El {
    cristal(l, col().w(ancho(l)).px(LADO).py(14.0).gap(12.0))
        .key(clave)
        .role("dialog")
        .label(crate::idioma::dicho(nombre))
        .pin(None, Some(ARRIBA), Some(10.0), None)
        .modal(true, cerrar)
        .child(
            row()
                .w_full()
                .items_center()
                .child(
                    text(nombre)
                        .role("heading")
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .grow(1.0),
                )
                .child(
                    IconButton::new(&icons::QUITAR)
                        .variant(IconButtonVariant::Ghost)
                        .dice(t!("Cerrar (Esc)"))
                        .on_press(cerrar)
                        .build(&l.k)
                        .key("cerrar-panel"),
                ),
        )
}

fn rotulo(l: &Lienzo, que: &str) -> El {
    text(que.to_owned())
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[1])
}

fn de_color([rojo, verde, azul]: [u8; 3]) -> Color {
    Color::srgb_u8(rojo, verde, azul)
}

/// Una muestra pequeña de cada estilo, sobre un trozo de imagen.
fn muestra(
    l: &Lienzo,
    nombre: &'static str,
    a: &Aspecto,
    puesto: bool,
    poner: impl Fn(&mut State) + 'static,
) -> El {
    use undaload_reproductor::Borde;
    let letra = if a.negrita {
        l.k.ty.ui_medium
    } else {
        l.k.ty.ui
    };
    let letra = text(t!("Hola"))
        .font(letra)
        .color(de_color(a.color))
        .a11y_hidden();
    let letra = match a.borde {
        Borde::Contorno => letra.text_stroke(1.2, Color::BLACK),
        Borde::Sombra => letra.text_shadow(1.0, 1.5, 2.0, Color::BLACK.alpha(0.85)),
        Borde::Franja | Borde::Caja => {
            let tapa = a.opacidad.or(a.borde.tapa()).unwrap_or(100.0) / 100.0;
            letra.px(5.0).py(1.0).fill(de_color(a.fondo).alpha(tapa))
        }
    };
    let marco = if puesto {
        l.tk.accent
    } else {
        l.tk.tinta[0].alpha(0.14)
    };
    col()
        .key(format!("estilo-{nombre}"))
        .role("radio")
        .label(crate::idioma::dicho(tf!("Estilo {nombre}")))
        .checked(puesto)
        .focusable(true)
        .focus_ring(2.0, 2.0, l.tk.accent)
        .radius(l.tk.r_ctl)
        .grow(1.0)
        .min_w(0.0)
        .gap(5.0)
        .items_center()
        .press_scale(0.97)
        .on_press(poner)
        .child(
            el().w_full()
                .h(44.0)
                .center()
                .radius(l.tk.r_ctl)
                .border(if puesto { 2.0 } else { 1.0 }, marco)
                // Mitad claro y mitad oscuro: ahí se ve cuál se lee en cualquier escena.
                .gradient(Color::srgb_u8(126, 158, 168), Color::srgb_u8(38, 48, 54))
                .child(letra),
        )
        .child(
            text(nombre)
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[usize::from(!puesto)]),
        )
}

fn color(
    l: &Lienzo,
    de_que: &str,
    nombre: &'static str,
    c: [u8; 3],
    puesto: bool,
    poner: fn(&mut Aspecto, [u8; 3]),
) -> El {
    el().key(format!("{de_que}-{nombre}"))
        .role("radio")
        .label(crate::idioma::dicho(nombre))
        .checked(puesto)
        .focusable(true)
        .focus_ring(2.0, 2.0, l.tk.accent)
        .size(26.0, 26.0)
        .radius(13.0)
        .center()
        .press_scale(0.94)
        .on_press(move |s: &mut State| aspecto::cambiar(s, true, |a| poner(a, c)))
        .child(
            el().size(20.0, 20.0)
                .radius(10.0)
                .fill(de_color(c))
                .border(
                    if puesto { 2.5 } else { 1.0 },
                    if puesto {
                        l.tk.accent
                    } else {
                        Color::BLACK.alpha(0.3)
                    },
                )
                .inert(),
        )
}

/// El interruptor de Ajustes, sin su fila.
fn interruptor(l: &Lienzo, nombre: &'static str, puesto: bool, cambiar: fn(&mut State)) -> El {
    super::ajustes::interruptor(l, nombre, puesto, cambiar).el
}

/// Una fila con su nombre a la izquierda y lo que se mueve a la derecha.
fn fila(l: &Lienzo, que: &str, dentro: El) -> El {
    row()
        .w_full()
        .min_h(28.0)
        .gap(12.0)
        .items_center()
        .child(rotulo(l, que).grow(1.0))
        .child(dentro)
}

fn subtitulos(s: &State, l: &Lienzo, v: &Viendo) -> El {
    let a = aspecto::actual(s);
    let del_mac = aspecto::el_del_mac(s);
    let es_el_del_mac = del_mac.is_some_and(|(_, puesto)| puesto);
    let tamano = reproduccion::tamano(s);
    let imagenes = aspecto::son_imagenes(v);
    let letra = if a.letra.is_empty() {
        t!("La de siempre").to_owned()
    } else {
        a.letra.clone()
    };
    let borde = BORDES.iter().position(|(b, _)| *b == a.borde);
    let regla = |clave: &'static str, valor: f32, en: std::ops::RangeInclusive<f32>, paso: f32| {
        Slider::new(clave, valor)
            .control_size(ControlSize::Small)
            .range(en)
            .keyboard_step(paso)
            .hide_label()
            .value_text(tf!("{valor:.0} %"))
            .width(168.0)
    };
    // Se abre desde la lista de subtítulos, que ya no está: el teclado vuelve a su botón.
    let caja = panel(l, "panel-subtitulos", t!("Cómo se leen"), aspecto::cerrar)
        .focus_return("pistas-subtitulos-trigger");
    let solo_el_tamano = imagenes.then(|| {
        rotulo(
            l,
            t!("Los que hay puestos son imágenes, como los de un disco: de ellos solo cambia el tamaño. \
                 Lo demás vale para los otros."),
        )
        .wrap()
    });
    let estilos =
        row()
            .key("estilos")
            .role("radiogroup")
            .label(t!("Estilo"))
            .w_full()
            .gap(8.0)
            // Solo si los ha cambiado en Accesibilidad: así vuelve a ellos después de probar otros.
            .children(del_mac.map(|(suyo, puesto)| {
                muestra(l, t!("Tu Mac"), suyo, puesto, aspecto::como_en_el_mac)
            }))
            .children(ESTILOS.map(|e| {
                let suyo = Aspecto {
                    color: e.color,
                    borde: e.borde,
                    negrita: e.negrita,
                    ..Aspecto::default()
                };
                let puesto = !es_el_del_mac && e.puesto(a);
                muestra(l, e.nombre, &suyo, puesto, move |s| {
                    aspecto::poner_estilo(s, e);
                })
            }));
    let dentro = lo_de_dentro(l, "subtitulos-dentro")
        .children(solo_el_tamano)
        .child(estilos)
        .child(fila(
            l,
            t!("Tamaño"),
            regla("tamano-subtitulos", tamano, TAMANOS, PASO_TAMANO)
                .label(t!("Tamaño de los subtítulos"))
                .on_change(|s: &mut State, valor: f32, _| {
                    let actual = reproduccion::tamano(s);
                    let valor = (valor / PASO_TAMANO).round() * PASO_TAMANO;
                    if (valor - actual).abs() > 0.1 {
                        reproduccion::cambiar_tamano(s, valor - actual);
                    }
                })
                .build(&l.k),
        ))
        .child(fila(
            l,
            t!("Altura"),
            regla(
                "altura-subtitulos",
                100.0 - a.altura,
                0.0..=90.0,
                PASO_ALTURA,
            )
            .label(t!("Altura de los subtítulos"))
            .value_text(if a.altura >= *ALTURAS.end() {
                t!("abajo").to_owned()
            } else {
                tf!("{:.0} % más arriba", 100.0 - a.altura)
            })
            .on_change(|s: &mut State, valor: f32, suelta| {
                aspecto::cambiar(s, suelta, |a| a.altura = 100.0 - valor.round());
            })
            .build(&l.k),
        ))
        .child(fila(
            l,
            t!("Letra"),
            Button::new(crate::idioma::dicho(letra.clone()))
                .on_press(|s: &mut State, tx: &mut Tx| {
                    aspecto::elegir_letra(s, "letra-subtitulos".to_owned(), tx);
                })
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Letra: {letra}")))
                .key("letra-subtitulos"),
        ))
        .child(fila(
            l,
            t!("Color"),
            row()
                .key("colores")
                .role("radiogroup")
                .label(t!("Color"))
                .gap(3.0)
                .children(
                    COLORES.map(|(n, c)| color(l, "color", n, c, a.color == c, |a, c| a.color = c)),
                ),
        ))
        .child(
            de_un_panel(
                l,
                t!("Lo que llevan detrás"),
                &BORDES.map(|(_, n)| n),
                borde,
                |s, i, _| aspecto::poner_borde(s, BORDES[i].0),
            )
            .key("borde-subtitulos"),
        )
        .children(detras_de_la_letra(l, a))
        .child(fila(
            l,
            t!("Negrita"),
            interruptor(l, t!("Negrita"), a.negrita, |s| {
                aspecto::cambiar(s, true, |a| a.negrita = !a.negrita);
            }),
        ))
        .child(fila(
            l,
            t!("También en los que traen su propio diseño"),
            interruptor(
                l,
                t!("También en los que traen su propio diseño"),
                !a.respetar,
                |s| aspecto::cambiar(s, true, |a| a.respetar = !a.respetar),
            ),
        ));
    caja.child(dentro)
}

/// De qué color es la franja o la caja, y cuánto tapa. Sin ninguna de las dos no hay nada que elegir.
fn detras_de_la_letra(l: &Lienzo, a: &Aspecto) -> Vec<El> {
    let Some(suya) = a.borde.tapa() else {
        return Vec::new();
    };
    let tapa = a.opacidad.unwrap_or(suya);
    vec![
        fila(
            l,
            t!("Fondo"),
            row()
                .key("fondos")
                .role("radiogroup")
                .label(t!("Color del fondo"))
                .gap(3.0)
                .children(FONDOS.map(|(n, c)| {
                    // También hay un blanco para la letra.
                    let nombre = n.to_lowercase();
                    color(l, "fondo", n, c, a.fondo == c, |a, c| a.fondo = c)
                        .label(crate::idioma::dicho(tf!("Fondo {nombre}")))
                })),
        ),
        fila(
            l,
            t!("Cuánto tapa"),
            Slider::new("opacidad-subtitulos", tapa)
                .control_size(ControlSize::Small)
                .range(OPACIDADES)
                .keyboard_step(PASO_OPACIDAD)
                .label(t!("Cuánto tapa el fondo"))
                .hide_label()
                .value_text(tf!("{tapa:.0} %"))
                .width(168.0)
                .on_change(|s: &mut State, valor: f32, suelta| {
                    aspecto::cambiar(s, suelta, |a| a.opacidad = Some(valor.round()));
                })
                .build(&l.k),
        ),
    ]
}

/// Cómo se ve la imagen. Lo que casi todo el mundo busca, arriba.
fn imagen(s: &State, l: &Lienzo) -> El {
    let r = revelado::actual(s);
    let boton = |clave: &'static str, nombre: &'static str, puesto: bool, hacer: fn(&mut State)| {
        Button::new(crate::idioma::dicho(nombre))
            .variant(if puesto {
                ButtonVariant::Neutral
            } else {
                ButtonVariant::Ghost
            })
            .on_press(hacer)
            .build(&l.k)
            .checked(puesto)
            .key(clave)
            .grow(1.0)
    };
    let caja = lo_de_dentro(l, "imagen-dentro")
        .child(
            row()
                .w_full()
                .gap(6.0)
                .child(boton(
                    "imagen-llenar",
                    t!("Llenar"),
                    r.llenar,
                    revelado::alternar_llenar,
                ))
                .child(boton(
                    "imagen-franjas",
                    t!("Sin franjas"),
                    r.recorte.is_some(),
                    |s| {
                        revelado::quitar_franjas(s);
                    },
                )),
        )
        .child(
            row()
                .w_full()
                .gap(6.0)
                .child(boton(
                    "imagen-girar",
                    t!("Girar"),
                    r.giro != 0,
                    revelado::girar,
                ))
                .child(boton("imagen-espejo", t!("Espejo"), r.espejo, |s| {
                    revelado::cambiar(s, true, |r| r.espejo = !r.espejo);
                })),
        );
    let caja = caja.children(Punto::TODOS.map(|p| {
        let valor = f32::from(p.de(&r));
        regulador(
            l,
            &format!("imagen-{}", p.nombre()),
            p.nombre(),
            valor / 100.0,
            format!("{valor:+.0}").replace("+0", "0"),
            move |s, valor, suelta| revelado::poner(s, p, valor * 100.0, suelta),
        )
    }));
    // Aleja la mitad de lo que acerca: con el cero en medio, cada lado va a su paso.
    let zum = r.zum;
    let forma = FORMAS.iter().position(|(_, f)| *f == r.forma);
    let caja = caja
        .child(regulador(
            l,
            "imagen-zum",
            t!("Acercar"),
            if zum < 0.0 { zum / ALEJA } else { zum },
            tf!("{:.0} %", zum.exp2() * 100.0),
            |s, valor, suelta| {
                revelado::cambiar(s, suelta, |r| {
                    r.zum = if valor < 0.0 { valor * ALEJA } else { valor };
                });
            },
        ))
        .child(rotulo(l, t!("Forma")))
        .child(
            de_un_panel(
                l,
                t!("Forma de la imagen"),
                &FORMAS.map(|(n, _)| n),
                forma,
                |s, i, _| revelado::cambiar(s, true, |r| r.forma = FORMAS[i].1),
            )
            .key("imagen-forma"),
        )
        .children(para_antiguos(s, l, &r));
    let caja = caja.child(
        row()
            .w_full()
            .items_center()
            .child(rotulo(l, t!("Se recuerda con este título")).grow(1.0))
            .child(
                Button::new(t!("Como viene"))
                    .variant(ButtonVariant::Ghost)
                    .disabled(r == undaload_reproductor::Revelado::default())
                    .on_press(revelado::como_viene)
                    .build(&l.k)
                    .label(t!("Dejar la imagen como viene"))
                    .key("imagen-como-viene"),
            ),
    );
    panel(l, "panel-imagen", t!("Imagen"), |s: &mut State| {
        s.cine.panel = None;
    })
    .child(caja)
}

/// Lo que se aleja como mucho, contando lo que se acerca como uno.
const ALEJA: f32 = 0.5;

/// Un regulador con el cero en medio y su número. `valor` va de -1 a 1.
fn regulador(
    l: &Lienzo,
    clave: &str,
    nombre: &'static str,
    valor: f32,
    dicho: String,
    cambiar: impl Fn(&mut State, f32, bool) + 'static,
) -> El {
    let mando = Slider::new(clave, valor)
        .control_size(ControlSize::Small)
        .range(-1.0..=1.0)
        .keyboard_step(0.05)
        .label(crate::idioma::dicho(nombre))
        .hide_label()
        .value_text(dicho.clone())
        .on_change(move |s: &mut State, valor: f32, suelta| {
            // Cerca del cero se queda en él: es como viene.
            cambiar(s, if valor.abs() < 0.03 { 0.0 } else { valor }, suelta);
        })
        .build(&sin_carril(l))
        .w_full();
    row()
        .w_full()
        .min_h(28.0)
        .gap(12.0)
        .items_center()
        .child(rotulo(l, nombre).w(l.k.text_size(72.0)).a11y_hidden())
        .child(
            el().grow(1.0)
                .min_w(0.0)
                .child(desde_el_centro(l, valor))
                .child(mando),
        )
        .child(
            rotulo(l, &dicho)
                .font_features([(*b"tnum", 1)])
                .align(Align::End)
                .w(l.k.text_size(42.0))
                .a11y_hidden(),
        )
}

/// Lo que solo hace falta con un vídeo antiguo, plegado. Si hay algo puesto, lo dice sin abrirlo.
fn para_antiguos(s: &State, l: &Lienzo, r: &undaload_reproductor::Revelado) -> Vec<El> {
    let cual = Plegado::DeAntes;
    let de_serie = undaload_reproductor::Revelado::default();
    let abierto = s.desplegados.contains(&cual);
    let mejora = MEJORAS.iter().position(|(x, _)| *x == r.mejora);
    let rayas = RAYAS.iter().position(|(x, _)| *x == r.rayas);
    let puesto = [
        mejora
            .filter(|_| r.mejora != de_serie.mejora)
            .map(|i| MEJORAS[i].1),
        rayas
            .filter(|_| r.rayas != de_serie.rayas)
            .map(|i| RAYAS[i].1),
    ];
    let puesto: Vec<&str> = puesto.into_iter().flatten().collect();
    let titulo = row()
        .key(cual.clave())
        .role("button")
        .label(crate::idioma::dicho(cual.titulo()))
        .expanded(abierto)
        .w_full()
        .min_h(28.0)
        .gap(6.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[1])
        .on_press(move |s: &mut State| {
            if !s.desplegados.remove(&cual) {
                s.desplegados.insert(cual);
            }
        })
        .child(
            icon(&icons::DESPLEGAR, 14.0)
                .color(l.tk.tinta[1])
                .rotate(if abierto {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                }),
        )
        .child(rotulo(l, cual.titulo()).grow(1.0))
        .child(rotulo(l, &puesto.join(" · ")).color(l.tk.accent));
    if !abierto {
        return vec![titulo];
    }
    vec![
        titulo,
        rotulo(l, t!("Más nítido, si es antiguo o pequeño")),
        de_un_panel(
            l,
            t!("Más nítido, si es antiguo o pequeño"),
            &MEJORAS.map(|(_, n)| n),
            mejora,
            |s, i, _| revelado::cambiar(s, true, |r| r.mejora = MEJORAS[i].0),
        )
        .key("imagen-mejora"),
        rotulo(l, t!("Quitar las rayas de la tele de antes")),
        de_un_panel(
            l,
            t!("Quitar las rayas de la tele de antes"),
            &RAYAS.map(|(_, n)| n),
            rayas,
            |s, i, _| revelado::cambiar(s, true, |r| r.rayas = RAYAS[i].0),
        )
        .key("imagen-rayas"),
    ]
}

/// Buscar subtítulos fuera.
fn traer(s: &State, l: &Lienzo, v: &Viendo) -> El {
    let caja = panel(l, "traer-subtitulos", reproduccion::traer::titulo(), |s| {
        s.cine.panel = None;
    });
    caja.focus_return("pistas-subtitulos-trigger")
        .child(buscar_fuera(s, l).child(de_aqui(s, l, v)))
}

/// Lo que se puede poner sin buscar en ningún sitio: lo de otro archivo y lo que se dice en el vídeo.
fn de_aqui(s: &State, l: &Lienzo, v: &Viendo) -> El {
    let caja = col().w_full().gap(8.0).pt(4.0);
    if let Some(o) = &v.oido {
        let va = tf!("Escuchando · {:.0} %", o.va * 100.0);
        return caja
            .child(
                text(va.clone())
                    .font(l.k.ty.ui)
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[0]),
            )
            .child(super::piezas::avance_largo(s, l, o.va, va))
            .child(
                row().child(
                    Button::new(t!("Dejarlo"))
                        .control_size(ControlSize::Small)
                        .on_press(oido::dejar)
                        .build(&l.k)
                        .key("dejar-de-escuchar"),
                ),
            );
    }
    let de_otro = Button::new(t!("De otro archivo…"))
        .on_press(|s: &mut State, tx: &mut Tx| ajenos::elegir(s, Tipo::Subtitulos, tx))
        .build(&l.k)
        .key("subtitulos-de-otro");
    let mut botones = row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .children(ajenos::se_puede(v).then_some(de_otro));
    if !oido::se_puede(s, v) {
        return caja.child(botones);
    }
    botones = botones.child(
        Button::new(t!("Sacarlos del sonido"))
            .on_press(|s: &mut State, tx: &mut Tx| {
                oido::sacar(s, "sacar-del-sonido".to_owned(), tx);
            })
            .build(&l.k)
            .key("sacar-del-sonido"),
    );
    let dicho = match oido::no_lo_oye(s, v) {
        Some(cual) => tf!("macOS no puede escuchar el {cual} en este Mac, así que estos hay que buscarlos."),
        None => t!(
            "Los escribe macOS con lo que oye, sin que nada salga de este Mac. Son automáticos: puede haber errores."
        )
        .to_owned(),
    };
    caja.child(botones).child(rotulo(l, &dicho).wrap())
}

fn buscar_fuera(s: &State, l: &Lienzo) -> El {
    use crate::reproduccion::traer::{self, Estado};
    let t = &s.cine.traer;
    let caja = lo_de_dentro(l, "traer-dentro");
    let frase = |que: String| text(que).font(l.k.ty.ui).color(l.tk.tinta[0]).wrap();
    if traer::sitios(s).is_empty() {
        if !traer::hay_sitios() {
            return caja.child(frase(
                t!("Todavía no hay ninguna web en la que buscarlos. Aquí puedes poner los que ya tengas.").to_owned(),
            ));
        }
        if s.preferencias.privada {
            return caja.child(frase((*crate::cuentas::CALLADAS).to_owned()));
        }
    }
    let buscando = matches!(t.estado, Estado::Buscando);
    let caja = caja.child(
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(
                TextInput::new(&t.titulo)
                    .label(t!("Título"))
                    .placeholder(super::piezas::ayuda(t!("Título")))
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.cine.traer.titulo)
                    .on_submit(|s: &mut State, _: &mut Tx| traer::buscar(s))
                    .build(&l.k)
                    .key("titulo-subtitulos")
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                Button::new(t!("Buscar"))
                    .disabled(buscando || t.titulo.text.trim().is_empty())
                    .on_press(traer::buscar)
                    .build(&l.k)
                    .key("buscar-esos"),
            ),
    );
    let idiomas = traer::idiomas(s);
    let en = formato::mayuscula(&traer::en_cuales(&idiomas));
    let caja = caja.child(
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(rotulo(l, t!("Idioma")))
            .child(el().grow(1.0))
            .child(
                Button::new(crate::idioma::dicho(en.clone()))
                    .control_size(ControlSize::Small)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        traer::elegir_idioma(s, "idioma-subtitulos".to_owned(), tx);
                    })
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!(
                        "Idioma en el que se buscan: {en}"
                    )))
                    .key("idioma-subtitulos"),
            ),
    );
    let aviso = |que: &str| {
        text(que.to_owned())
            .role("alert")
            .font(l.k.ty.text_small)
            .color(l.tk.warn)
            .wrap()
    };
    match &t.estado {
        Estado::Quieto => caja,
        Estado::Buscando => caja.child(
            row()
                .gap(10.0)
                .items_center()
                .live_region(rune::LiveRegion::Polite)
                .child(olita(l))
                .child(frase(t!("Buscando").to_owned())),
        ),
        Estado::Fallo(motivo) => caja.child(aviso(motivo)),
        Estado::Hay(lista, fallo) if lista.is_empty() => caja
            .child(frase(
                match &idiomas[..] {
                    [uno] => tf!(
                        "No hay ninguno en {}. Prueba con el título original o con otro idioma.",
                        traer::en_cuales(std::slice::from_ref(uno))
                    ),
                    varios => tf!(
                        "No hay ninguno en tus idiomas: {}. Prueba con el título original o con otro idioma.",
                        traer::en_cuales(varios)
                    ),
                },
            ))
            .children(fallo.as_deref().map(aviso)),
        Estado::Hay(lista, fallo) => caja
            .child(
                col()
                    .key("subtitulos-hallados")
                    .role("list")
                    .label(t!("Subtítulos que hay"))
                    .w_full()
                    .max_h((hueco_de_un_panel(l) * 0.68).max(96.0).min((l.alto * 0.45).max(140.0)))
                    .gap(2.0)
                    .scroll(ScrollSpec::default())
                    .children(lista.iter().enumerate().map(|(i, h)| hallado(l, t, i, h))),
            )
            .children(t.fallo.as_deref().or(fallo.as_deref()).map(aviso))
            .children(t.quedan.map(|n| {
                rotulo(
                    l,
                    &quedan_hoy(n),
                )
            })),
    }
}

/// Las descargas que deja hoy el sitio.
fn quedan_hoy(n: u64) -> String {
    tf!("Hoy quedan {n} descargas")
}

fn hallado(
    l: &Lienzo,
    t: &crate::reproduccion::traer::Traer,
    i: usize,
    h: &undaload_sources::subtitulos::Hallado,
) -> El {
    use crate::reproduccion::traer;
    let idioma = reproduccion::nombre_de_idioma(h.variante.as_deref().unwrap_or(&h.idioma));
    let (ya, viene) = (t.traidos.contains(&i), t.trayendo == Some(i));
    let detalle = traer::detalle(h);
    let estado = if ya {
        t!(", ya puestos")
    } else if viene {
        t!(", trayéndolos")
    } else {
        ""
    };
    let mut pieza = row()
        .key(format!("hallado-{i}"))
        .role("button")
        .label(crate::idioma::dicho(format!(
            "{idioma} · {}, {detalle}{estado}",
            h.para
        )))
        .w_full()
        .px(8.0)
        .py(6.0)
        .gap(10.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(format!("{idioma} · {}", h.para))
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(rotulo(l, &detalle).truncate()),
        );
    if viene {
        pieza = pieza.child(olita(l));
    } else if ya {
        pieza = pieza.child(icon(&icons::HECHO, 16.0).color(l.tk.accent));
    }
    if t.trayendo.is_some() || ya {
        return pieza.disabled(true);
    }
    pieza
        .focusable(true)
        .focus_ring(2.0, -2.0, l.tk.accent)
        .hover_fill(l.tk.fill[1])
        .on_press(move |s: &mut State| traer::traer(s, i))
}

fn minuto(s: &State, l: &Lienzo) -> El {
    let campo = s.cine.minuto.clone().unwrap_or_default();
    let vale = capitulos::vale(s);
    let dura = s.viendo.as_ref().and_then(|v| v.duracion).unwrap_or(0.0);
    let ayuda = if vale {
        tf!(
            "Por ejemplo, 12 o 1:05:30. Dura {}",
            formato::reloj(dura as u64)
        )
    } else {
        tf!(
            "Tiene que estar entre 0:00 y {}",
            formato::reloj(dura as u64)
        )
    };
    cristal(l, col().w(300.0).padding(14.0).gap(8.0))
        .key("panel-minuto")
        .pin(None, Some(CABECERA + 14.0), Some(10.0), None)
        .role("dialog")
        .label(t!("Ir a un minuto"))
        .modal(true, |s: &mut State| s.cine.minuto = None)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    TextInput::new(&campo)
                        .label(t!("Minuto"))
                        .placeholder(super::piezas::ayuda(t!("Minuto")))
                        .width(None)
                        .on_edit(|s: &mut State| s.cine.minuto.get_or_insert_default())
                        .on_submit(|s: &mut State, _: &mut Tx| capitulos::ir_al_minuto(s))
                        .build(&l.k)
                        .key(CAMPO)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    Button::new(t!("Ir"))
                        .disabled(!vale || campo.text.trim().is_empty())
                        .on_press(capitulos::ir_al_minuto)
                        .build(&l.k)
                        .key("ir-al-minuto"),
                ),
        )
        .child(
            text(ayuda)
                .role(if vale { "text" } else { "alert" })
                .font(l.k.ty.text_small)
                .color(if vale { l.tk.tinta[1] } else { l.tk.warn })
                .wrap(),
        )
}

/// A qué puesto va la que se arrastra.
fn destino(de: usize, puntos: f32, alto: f32, cuantas: usize) -> usize {
    de.saturating_add_signed((puntos / alto).round() as isize)
        .min(cuantas.saturating_sub(1))
}

fn una(s: &State, l: &Lienzo, i: usize, p: &PorVer, cuantas: usize) -> El {
    let (n, alto) = (p.n, l.k.text_size(FILA));
    let titulo = if p.adulta && crate::candado::tapado(s) {
        t!("Algo de Adultos").to_owned()
    } else {
        p.titulo.clone()
    };
    let (corrida, en_la_mano) = match s.cine.arrastre {
        Some((suya, _, puntos)) if suya == n => (puntos, true),
        Some((_, de, puntos)) => {
            let a = destino(de, puntos, alto, cuantas);
            let corrida = if de < i && i <= a {
                -alto
            } else if a <= i && i < de {
                alto
            } else {
                0.0
            };
            (corrida, false)
        }
        None => (0.0, false),
    };
    let asa = el()
        .key("asa")
        .w(24.0)
        .h(32.0)
        .center()
        .a11y_hidden()
        .child(icon(&icons::ASA, 16.0).color(l.tk.tinta[1]))
        .on_drag(
            move |s: &mut State, d: &mut Drag, tx: &mut Tx| match d.phase {
                Phase::Down => {
                    s.cine.arrastre = Some((n, i, 0.0));
                    tx.instant();
                }
                Phase::Move => s.cine.arrastre = Some((n, i, d.dy)),
                Phase::Up => {
                    s.cine.arrastre = None;
                    let a = destino(i, d.dy, alto, cuantas);
                    if !d.cancelled() && a != i {
                        detras::mover(s, n, a);
                    }
                    tx.instant();
                }
            },
        );
    let teclas = move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
        // ⌥ con las flechas ordena, y suprimir quita: lo mismo que con el ratón.
        let pasos = match ev.key {
            Key::Up if ev.mods.alt => -1,
            Key::Down if ev.mods.alt => 1,
            Key::Backspace | Key::Delete => {
                detras::quitar(s, n);
                return true;
            }
            _ => return false,
        };
        let a = i.saturating_add_signed(pasos).min(cuantas - 1);
        detras::empujar(s, n, pasos);
        tx.announce(tf!("Puesto {}", a + 1), rune::LiveRegion::Polite);
        true
    };
    let pieza = row()
        .key(format!("por-ver-{n}"))
        .on_secondary_press(menus::al_pulsar(Sobre::PorVer(n)))
        .role("listitem")
        .label(crate::idioma::dicho(titulo.clone()))
        .w_full()
        .h(alto)
        .pl(10.0)
        .gap(4.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[0])
        .child(
            row()
                .key("ver-este")
                .role("button")
                .label(crate::idioma::dicho(tf!("Ver ya: {titulo}")))
                .focusable(true)
                .focus_ring(2.0, 2.0, l.tk.accent)
                .radius(l.tk.r_chip)
                .h_full()
                .grow(1.0)
                .min_w(0.0)
                .items_center()
                .on_key(teclas)
                .on_press(move |s: &mut State| detras::abrir_este(s, n))
                .child(
                    text(titulo.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .shrink(),
                ),
        )
        .child(
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::GhostMuted)
                .dice_corto(t!("Quitar de la lista"), tf!("Quitar {titulo} de la lista"))
                .on_press(move |s: &mut State| detras::quitar(s, n))
                .build(&l.k)
                .key("quitar-de-la-lista"),
        )
        .child(asa)
        .offset(0.0, corrida);
    if en_la_mano {
        pieza
            .offset_motion(rune::Anim::INSTANT)
            .fill(l.tk.bg[2])
            .shadow(6.0, 18.0, Color::BLACK.alpha(0.35))
            .paint_order(1)
    } else {
        pieza.offset_motion(rune::Spring::new(0.26, 0.0))
    }
}

/// Lo que viene después.
fn lista(s: &State, l: &Lienzo, v: &Viendo) -> El {
    let cola = s.cine.detras.cola();
    let caja = panel(
        l,
        "lista-de-detras",
        t!("A continuación"),
        |s: &mut State| {
            s.cine.lista = false;
        },
    );
    let mut dentro = lo_de_dentro(l, "lista-dentro");
    if cola.is_empty() {
        let dicho = match &v.siguiente {
            Some(x) => tf!("Después va «{}», que es el que le sigue.", x.titulo),
            None => t!("Después no va nada.").to_owned(),
        };
        dentro = dentro
            .child(text(dicho).font(l.k.ty.ui).color(l.tk.tinta[0]).wrap())
            .child(
                rotulo(
                    l,
                    t!("Para poner otros, pulsa un vídeo con el botón derecho en Descargas o en la Biblioteca y \
                     elige «Poner a continuación»."),
                )
                .wrap(),
            );
    } else {
        // Debajo van el botón de vaciar y el interruptor: la lista les deja su sitio, y como poco enseña una fila y media.
        let fila = l.k.text_size(FILA);
        let suyo = hueco_de_un_panel(l) - 2.0 * (l.k.text_size(28.0) + 12.0);
        let alto = (cola.len() as f32 * fila)
            .min(suyo.max(fila * 1.5))
            .min((l.alto * 0.5).max(120.0));
        dentro = dentro.child(
            col()
                .key("por-ver")
                .role("list")
                .label(t!("Lo que viene después"))
                .w_full()
                .h(alto)
                .scroll(ScrollSpec::default())
                .children(
                    cola.iter()
                        .enumerate()
                        .map(|(i, p)| una(s, l, i, p, cola.len())),
                ),
        );
        dentro = dentro.child(
            row().w_full().child(el().grow(1.0)).child(
                Button::new(t!("Vaciar"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(detras::vaciar)
                    .build(&l.k)
                    .label(t!("Vaciar la lista"))
                    .key("vaciar-lista"),
            ),
        );
    }
    caja.child(dentro.child(fila(
        l,
        t!("Pasar solo al siguiente"),
        interruptor(
            l,
            t!("Pasar solo al siguiente"),
            s.preferencias.cine.seguido,
            |s| crate::runtime::preferir(s, |p| p.cine.seguido = !p.cine.seguido),
        ),
    )))
}

/// Los datos técnicos, arriba a la izquierda, sin tapar la imagen más de lo justo.
pub(super) fn datos(l: &Lienzo, v: &Viendo) -> Option<El> {
    let m = v.medidas.as_ref()?;
    let renglones = medidas::renglones(m);
    Some(
        cristal(
            l,
            col()
                .px(14.0)
                .py(10.0)
                .gap(3.0)
                .max_w((l.ancho - 20.0).min(460.0)),
        )
        .key("datos-tecnicos")
        .role("group")
        .label(t!("Datos técnicos"))
        .pin(Some(12.0), Some(CABECERA + 14.0), None, None)
        .inert()
        .children(if renglones.is_empty() {
            vec![rotulo(l, t!("Mirando…"))]
        } else {
            renglones
                .into_iter()
                .map(|(que, valor)| {
                    row()
                        .key(format!("dato-{que}"))
                        .role("group")
                        .label(crate::idioma::dicho(format!("{que}: {valor}")))
                        .gap(12.0)
                        .items_start()
                        .child(rotulo(l, que).w(l.k.text_size(112.0)))
                        .child(
                            text(valor)
                                .font(l.k.ty.text_small)
                                .font_features([(*b"tnum", 1)])
                                .color(l.tk.tinta[0])
                                .align(Align::Start)
                                .wrap()
                                .shrink(),
                        )
                })
                .collect()
        }),
    )
}

/// Con qué está hecho un archivo: una línea, y al pulsarla, todo.
pub(crate) fn tecnica(s: &State, l: &Lienzo, ruta: &std::path::Path) -> Option<El> {
    use crate::reproduccion::tecnica::{renglones, resumen};
    let t = s.cine.tecnicas.de(ruta)?;
    let abierta = s.cine.tecnicas.abierta;
    let linea = resumen(t);
    let cabeza = row()
        .key("tecnica")
        .role("button")
        .label(crate::idioma::dicho(tf!("Datos técnicos: {linea}")))
        .expanded(abierta)
        .focusable(true)
        .focus_ring(2.0, 2.0, l.tk.accent)
        .radius(l.tk.r_chip)
        .w_full()
        .gap(6.0)
        .items_start()
        .on_press(|s: &mut State| s.cine.tecnicas.abierta = !s.cine.tecnicas.abierta)
        .child(
            text(linea)
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[1])
                .wrap()
                .shrink(),
        )
        .child(
            icon(&icons::DESPLEGAR, 14.0)
                .color(l.tk.tinta[2])
                .rotate(if abierta {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                }),
        );
    let resto = abierta.then(|| {
        col()
            .key("tecnica-entera")
            .w_full()
            .gap(5.0)
            .children(renglones(t).into_iter().map(|(que, valor)| {
                row()
                    .key(format!("tecnica-{que}"))
                    .role("group")
                    .label(crate::idioma::dicho(format!("{que}: {valor}")))
                    .w_full()
                    .gap(12.0)
                    .items_start()
                    .child(
                        text(que)
                            .font(l.k.ty.text_small)
                            .color(l.tk.tinta[2])
                            .w(l.k.text_size(78.0)),
                    )
                    .child(
                        text(valor)
                            .font(l.k.ty.text_small)
                            .font_features([(*b"tnum", 1)])
                            .color(l.tk.tinta[0])
                            .selectable(true)
                            .wrap()
                            .shrink(),
                    )
            }))
    });
    Some(col().w_full().gap(8.0).child(cabeza).children(resto))
}

#[cfg(test)]
mod tests {
    use super::destino;

    #[test]
    fn cae_en_el_hueco_mas_cercano_y_nunca_fuera() {
        assert_eq!(destino(2, 24.0, 40.0, 5), 3);
        assert_eq!(destino(2, -900.0, 40.0, 5), 0);
        assert_eq!(destino(2, 900.0, 40.0, 5), 4);
        assert_eq!(destino(0, 0.0, 40.0, 0), 0);
    }
}
