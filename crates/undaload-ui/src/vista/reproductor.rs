//! El reproductor: la imagen ocupa la ventana y encima van, de cristal, los controles, que se
//! apartan solos. Siempre en oscuro, como una sala.

use crate::idioma::text;
use rune::{
    Align, Color, Curve, Drag, Easing, El, Phase, SurfaceFit, TextStyle, Transition, Tx, col, el,
    row,
};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Menu, MenuEntry, MenuItem,
    Placement, Slider,
};
use undaload_engines::componentes::{Componente, EstadoComponente};
use undaload_reproductor::Tipo;

use super::marea::{Mar, marea, olita};
use super::ola::{Lugar, ola_viva};
use super::piezas::{avance_largo, con_tecla, cristal, principal};
use super::trama::{Agua, tramado};
use super::vidrio::{HACIA_ARRIBA, desplegar, entrar_en_la_lista};
use super::{CABECERA, Lienzo, sobre_el_agua};
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::reproduccion::arreglar::Arreglo;
use crate::reproduccion::{
    self, Fase, Lista, PASO_DESFASE, PASO_RETRASO, PASO_TAMANO, TAMANOS, Viendo, ajenos, arreglar,
    aspecto, capitulos, ceder, ceder::Cede, detras, mandos, nombradas, repetir, revelado,
    revelado::Voz, rueda, salidas, traer, tramos,
};
use crate::state::State;
use crate::vista::piezas::Dice as _;

/// Lo más ancho que llega a ser el panel de controles.
const PANEL: f32 = 780.0;
/// Lo que se separan las listas de su botón, para no tapar la barra de tiempo.
const ENCIMA: f32 = 54.0;
/// Mayor que el del volumen: moverse por el vídeo es lo que más se hace.
const TIRADOR: f32 = 18.0;
const CARRIL: f32 = 4.0;
/// Lo que tarda el fondo negro en tapar la app.
const FONDO: f32 = 0.12;
/// Alto en el que se puede agarrar la barra de tiempo.
const AGARRE: f32 = 24.0;
/// Lo que hay entre el borde del panel y la barra, y lo que se separa de él la vista previa.
const ARRIBA_DEL_PANEL: f32 = 10.0;
const SOBRE_EL_PANEL: f32 = 6.0;

/// La capa entera, si se está viendo algo. Las listas desplegadas van en `capas`. La acompaña el
/// color de su fondo.
pub fn capa(
    s: &State,
    l: &Lienzo,
    margen_botones: f32,
    capas: &mut Vec<El>,
) -> Option<(El, Color)> {
    let v = reproduccion::en_la_ventana(s)?;
    // En un fallo no hay imagen que mande: lleva la luz de la app, como en los visores.
    let fallo = matches!(v.fase, Fase::Fallo(_));
    let l = &if fallo { l.clone() } else { l.de_noche(s) };
    let vidrio = &l.en_vidrio();
    let visible = if v.controles { 1.0 } else { 0.0 };
    let se_apaga = |pieza: El| apagable(v, pieza, visible);
    let fondo = if fallo { l.tk.bg[1] } else { Color::BLACK };
    let mut sala = col()
        .key("reproductor")
        .role("dialog")
        .label(crate::idioma::dicho(tf!("Reproductor: {}", v.titulo)))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(fondo)
        // Primero se va lo de debajo y luego entra el título; al cerrar, al revés (`vista::telon`). Nunca se leen a
        // la vez.
        .transition(Transition::opacity())
        .transition_motion(
            Curve::tween(FONDO, Easing::EASE_OUT),
            Curve::tween(super::SALIR, Easing::EASE_IN),
        )
        .modal_tx(false, reproduccion::escapar)
        // En cualquier punto, también sobre los controles: es de lo que se ve.
        .on_secondary_press(|s: &mut State, p: rune::PointerPress, tx: &mut Tx| {
            if s.viendo.as_ref().is_some_and(Viendo::es_musica) {
                menus::abrir(s, Sobre::LoQueSuena, p, tx);
            } else {
                mandos::abrir_menu(s, p, tx);
            }
        })
        .on_pointer_move_local(|s: &mut State, _, tx: &mut Tx| {
            if let Some(v) = &s.viendo {
                v.movido.set(true);
                if v.controles {
                    // Solo se apunta que se ha movido: no hay nada que volver a montar.
                    tx.live_only();
                } else {
                    tx.request_poll();
                }
            }
            s.cine.tocado();
        })
        .child(imagen(s, l, v));
    if v.es_musica() {
        // Mientras se ve entera no hay barra debajo: al recogerla, el teclado sigue en ella.
        sala = sala.focus_return("abrir-musica");
    }
    // Dos sombras para que lo de encima se lea sobre cualquier imagen.
    if v.con_imagen() && (v.fase == Fase::Abierto || v.tele.is_some()) {
        let negro = |a: f32| Color { a, ..Color::BLACK };
        sala = sala
            .child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h(110.0)
                    .inert()
                    .opacity(visible)
                    .gradient(negro(0.62), negro(0.0)),
            )
            .child(
                el().key("sombra-abajo")
                    .pin(Some(0.0), None, Some(0.0), Some(0.0))
                    .h(200.0)
                    .inert()
                    .opacity(visible)
                    .gradient(negro(0.0), negro(0.55)),
            );
    }
    sala = sala
        .child(se_apaga(cabecera(s, l, v, margen_botones)))
        .children(v.tema.is_none().then(|| letrero(vidrio, v)).flatten())
        .children(super::cine::datos(vidrio, v))
        .children(saltar(vidrio, v));
    super::cine::encima(s, vidrio, v, capas);
    if v.fase == Fase::Abierto {
        sala = sala.child(
            row()
                .key("pie-reproductor")
                .pin(
                    Some(0.0),
                    None,
                    Some(0.0),
                    Some(if l.compacto { 10.0 } else { 20.0 }),
                )
                .justify_center()
                // La opacidad va en la pieza: en su fila, el vidrio no vería la imagen.
                .child(se_apaga(if v.es_musica() {
                    super::musica::capsula(s, vidrio, v, capas)
                } else {
                    controles(s, vidrio, v, capas)
                })),
        );
    }
    Some((sala, fondo))
}

/// Se apaga y se enciende sin dejar de estar: con VoiceOver o con el teclado se llega igual. Apagada no recibe el
/// puntero, y pulsar ahí es pulsar la imagen.
pub(super) fn apagable(v: &Viendo, pieza: El, visible: f32) -> El {
    v.velo.set(visible);
    pieza.live_opacity(
        v.velo
            .smooth_with(Curve::tween(0.16, Easing::EASE_OUT))
            .rest_with(Curve::tween(0.22, Easing::EASE_OUT)),
    )
}

/// La imagen, o lo que hay en su sitio.
fn imagen(s: &State, l: &Lienzo, v: &Viendo) -> El {
    let mut hueco = el()
        .key("imagen")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .on_layout(|s: &mut State, [_, _, ancho, alto]: [f32; 4]| {
            if let Some(v) = &s.viendo {
                v.hueco.set([ancho, alto]);
            }
        });
    hueco = super::imagen::poner(hueco, v);
    // Con la música, lo que se ve encima es suyo y tiene su propio botón de pausa.
    if v.fase == Fase::Abierto && v.tema.is_none() {
        hueco = hueco
            .label(crate::idioma::dicho(if v.pausa {
                t!("Seguir"; "lo que está parado")
            } else {
                t!("Pausar")
            }))
            .on_background_press(|s: &mut State| reproduccion::alternar_pausa(s))
            .on_double_press(|s: &mut State, tx: &mut Tx| reproduccion::alternar_pantalla(s, tx))
            .on_wheel(rueda::mover)
            .on_magnify(rueda::pellizcar);
    }
    if v.en_la_tele() {
        hueco = hueco.child(super::tele::fuera(s, l, v));
    }
    let mensaje = match &v.fase {
        Fase::Abriendo if v.tarda => Some(espera(l, &reproduccion::por_que_tarda(s, v))),
        Fase::Abriendo => Some(espera(l, t!("Abriendo"))),
        Fase::Revisando(cuanto) => Some(primera_vez(s, l, Some(*cuanto))),
        Fase::Instalando => Some(primera_vez(s, l, instalado(s))),
        Fase::Abierto if v.espera_a_que_llegue().is_some() => trayendo(s, l, v),
        Fase::Abierto if (v.esperando || v.tarda_en_saltar && !v.de_audio) && !v.en_la_tele() => {
            Some(espera(l, &reproduccion::a_que_se_espera(s, v)))
        }
        Fase::Fallo(motivo) => Some(fallo(s, l, v, motivo)),
        Fase::Abierto => super::tele::corte(l, v).or_else(|| ofrecer(s, l, v)),
    };
    if v.fase == Fase::Abierto && !v.con_imagen() && !v.en_la_tele() {
        hueco = hueco.child(if v.es_musica() {
            super::musica::escenario(s, l, v)
        } else {
            disco(s, l, v)
        });
    }
    hueco.children(mensaje)
}

/// Lo que se dice un momento: lo que acaba de cambiar con una tecla. A VoiceOver se lo cuenta el latido.
fn letrero(l: &Lienzo, v: &Viendo) -> Option<El> {
    let que = v.letrero()?;
    Some(
        row()
            .key("letrero")
            .pin(Some(0.0), Some(CABECERA + 20.0), Some(0.0), None)
            .justify_center()
            .inert()
            .child(
                cristal(l, row().px(14.0).py(8.0)).child(
                    text(que.to_owned())
                        .font(l.k.ty.ui_medium)
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[0]),
                ),
            ),
    )
}

/// Saltar la cabecera o pasar al siguiente en los créditos: aparece al llegar, encima de los controles.
fn saltar(l: &Lienzo, v: &Viendo) -> Option<El> {
    let que = tramos::a_la_vista(v)?;
    Some(
        row()
            .key("saltar-tramo")
            .pin(
                None,
                None,
                Some(if l.compacto { 12.0 } else { 24.0 }),
                Some(if l.compacto { 150.0 } else { 120.0 }),
            )
            .live_region(rune::LiveRegion::Polite)
            .transition(Transition::opacity())
            // Sobre su vidrio: encima de una imagen blanca también se lee.
            .child(
                cristal(l, row()).child(
                    con_tecla(l, Button::new(crate::idioma::dicho(que)), "E")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Large)
                        .on_press(tramos::saltar)
                        .build(&l.k)
                        .key("saltar-tramo-boton"),
                ),
            ),
    )
}

/// Seguir por donde se dejó, o pasar a lo siguiente cuando acaba.
fn ofrecer(s: &State, l: &Lienzo, v: &Viendo) -> Option<El> {
    let grande =
        |texto: String| Button::new(crate::idioma::dicho(texto)).control_size(ControlSize::Large);
    let (titulo, detalle, si, no) = if let Some(segundo) = v.ofrece {
        (
            t!("Ya empezaste a verlo"),
            v.de_otro
                .as_ref()
                .map(|o| tf!("Por ahí ibas en {}", o.nombre)),
            grande(tf!("Seguir por {}", formato::reloj(segundo as u64)))
                .on_press(reproduccion::seguir),
            grande(t!("Desde el principio").to_owned()).on_press(reproduccion::desde_el_principio),
        )
    } else {
        let siguiente = v.siguiente.as_ref().filter(|_| v.acabado)?;
        let titulo = Some(siguiente.titulo.clone());
        match (detras::faltan(s), s.cine.detras.paso()) {
            (Some(faltan), _) => (
                t!("A continuación"),
                titulo,
                grande(tf!("Ver ya (en {faltan} s)")).on_press(reproduccion::ver_siguiente),
                grande(t!("Quedarme aquí").to_owned()).on_press(detras::quedarse),
            ),
            (None, detras::Paso::Preguntando) => (
                t!("¿Sigues ahí?"),
                Some(tf!("Después va «{}»", siguiente.titulo)),
                grande(t!("Seguir viendo").to_owned()).on_press(detras::sigo_aqui),
                grande(t!("Quedarme aquí").to_owned()).on_press(detras::quedarse),
            ),
            _ => (
                t!("A continuación"),
                titulo,
                con_tecla(l, grande(t!("Ver el siguiente").to_owned()), "N")
                    .on_press(reproduccion::ver_siguiente),
                grande(t!("Volver a ver este").to_owned())
                    .on_press(reproduccion::desde_el_principio),
            ),
        }
    };
    let titulo = if v.de_audio && v.ofrece.is_some() {
        t!("Ya empezaste a oírlo")
    } else {
        titulo
    };
    // Los dos habían avanzado sin saberlo: lo de este Mac no se pierde.
    let aqui = v.ofrece.and(v.de_otro.as_ref()).and_then(|o| o.aqui);
    let aqui = aqui.map(|t| {
        grande(tf!("Por {}, como aquí", formato::reloj(t as u64)))
            .on_press(reproduccion::seguir_por_aqui)
            .build(&l.k)
            .key("ofrecer-aqui")
    });
    let botones = if l.compacto || aqui.is_some() {
        col()
    } else {
        row()
    };
    Some(
        col()
            .key("ofrecer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .px(20.0)
            .pb(60.0)
            .center()
            .child(
                cristal(l, col().padding(20.0).gap(6.0).items_center().max_w(420.0))
                    .role("group")
                    .label(crate::idioma::dicho(titulo))
                    // Pulsar al lado de los botones no es pulsar la imagen.
                    .on_background_press(|_: &mut State| {})
                    .child(
                        text(titulo)
                            .role("heading")
                            .font(l.k.ty.body_medium)
                            .color(l.tk.tinta[0]),
                    )
                    .children(detalle.map(|d| {
                        text(d)
                            .font(l.k.ty.ui)
                            .color(l.tk.tinta[0])
                            .align(Align::Center)
                            .wrap_anywhere()
                            .max_lines(2)
                    }))
                    .child(
                        botones
                            .pt(10.0)
                            .gap(8.0)
                            .items_center()
                            .child(
                                si.skin(principal(&l.k, &l.tk))
                                    .build(&l.k)
                                    .key("ofrecer-si"),
                            )
                            .children(aqui)
                            .child(no.build(&l.k).key("ofrecer-no")),
                    ),
            ),
    )
}

/// Sin imagen: la ola y el mar en calma, que es lo que suena.
fn disco(s: &State, l: &Lienzo, v: &Viendo) -> El {
    col()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert()
        .fill(l.tk.bg[1])
        .child(marea(l, &s.oceano, Mar::Calma))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .px(24.0)
                .pb(220.0)
                .gap(20.0)
                .center()
                .child(ola_viva(s, l, Lugar::Disco, 225.0))
                .child(
                    text(v.titulo.clone())
                        .font(l.k.text(TextStyle::new(20.0, 600.0)))
                        .color(l.tk.tinta[0])
                        .align(Align::Center)
                        .wrap_anywhere()
                        .max_lines(3)
                        .max_w(520.0),
                ),
        )
}

/// Cuánto lleva la instalación del reproductor, si está en marcha.
fn instalado(s: &State) -> Option<f32> {
    match s.componentes.get(&Componente::Reproductor) {
        Some(EstadoComponente::Preparando { progreso, .. }) => Some(*progreso),
        _ => None,
    }
}

/// Instalar el reproductor, y que macOS lo revise, solo pasa una vez: se dice, para que nadie piense que
/// abrir un vídeo tarda siempre lo mismo.
fn primera_vez(s: &State, l: &Lienzo, avance: Option<f32>) -> El {
    let pieza = cristal(l, col().px(20.0).py(16.0).gap(10.0).max_w(360.0))
        .live_region(rune::LiveRegion::Polite)
        .child(
            row()
                .gap(12.0)
                .items_center()
                .children(avance.is_none().then(|| olita(l)))
                .child(
                    text(t!("Preparando el vídeo por primera vez"))
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap()
                        .shrink(),
                ),
        )
        .children(avance.map(|cuanto| avance_largo(s, l, cuanto, t!("Preparación del vídeo"))));
    en_el_centro(
        pieza.child(
            text(t!("Solo pasa una vez. Empezará solo."))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .wrap(),
        ),
    )
}

/// Se va a un segundo que aún no ha llegado: hasta dónde y cuánto falta, con salida.
fn trayendo(s: &State, l: &Lienzo, v: &Viendo) -> Option<El> {
    let vuelo = v.en_linea.as_ref()?;
    let hacia = vuelo.hacia?;
    let parte = vuelo.parte();
    let pieza = cristal(l, col().px(20.0).py(16.0).gap(12.0).w(320.0))
        .child(
            row()
                .gap(12.0)
                .items_center()
                .live_region(rune::LiveRegion::Polite)
                .children(parte.is_none().then(|| olita(l)))
                .child(
                    text(tf!("Llegando hasta {}", formato::reloj(hacia as u64)))
                        .font(l.k.ty.ui_medium)
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[0]),
                ),
        )
        .children(parte.map(|parte| avance_largo(s, l, parte, t!("Lo que ha llegado"))))
        .children((vuelo.nadie || vuelo.solo_desde_el_principio()).then(|| {
            text(if vuelo.nadie {
                t!("Su web ha dejado de enviarlo.")
            } else {
                t!("No está descargado: llega siempre desde el principio.")
            })
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .wrap()
        }))
        .children(vuelo.nadie.then(|| {
            Button::new(t!("Reintentar"))
                .on_press(reproduccion::reintentar)
                .build(&l.k)
                .key("reintentar-desde-ahi")
        }))
        .child(
            Button::new(crate::idioma::dicho(if v.ahora() < 1.0 {
                t!("Desde el principio")
            } else {
                t!("Seguir donde estaba")
            }))
            .on_press(reproduccion::no_esperar)
            .build(&l.k)
            .key("no-esperar"),
        );
    Some(
        col()
            .key("trayendo")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .px(20.0)
            .child(pieza),
    )
}

fn espera(l: &Lienzo, que: &str) -> El {
    en_el_centro(
        cristal(l, row().px(18.0).py(12.0).gap(12.0).items_center())
            .live_region(rune::LiveRegion::Polite)
            .child(olita(l))
            .child(
                text(que)
                    .font(l.k.ty.ui)
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[0])
                    .wrap()
                    .shrink(),
            ),
    )
}

fn en_el_centro(pieza: El) -> El {
    col()
        .key("espera")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .px(20.0)
        .inert()
        .child(pieza)
}

/// Se está haciendo una copia arreglada de lo que no se abre: cuánto lleva, con salida.
fn arreglando(s: &State, l: &Lienzo, va: f32) -> El {
    let dicho = tf!("Arreglándolo · {:.0} %", va * 100.0);
    col()
        .key("arreglando")
        .w_full()
        .max_w(320.0)
        .gap(12.0)
        .items_center()
        .child(
            text(dicho.clone())
                .font(l.k.ty.body_medium)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[0]),
        )
        .child(avance_largo(s, l, va, dicho))
        .child(que_se_hace(l))
        .child(
            Button::new(t!("Dejarlo"))
                .control_size(ControlSize::Large)
                .on_press(arreglar::dejar)
                .build(&l.k)
                .key("dejar-de-arreglar")
                .mt(6.0),
        )
}

fn que_se_hace(l: &Lienzo) -> El {
    text(t!("Queda en una copia a su lado. El original no se toca."))
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[1])
        .align(Align::Center)
        .wrap()
        .max_w(440.0)
}

fn fallo(s: &State, l: &Lienzo, v: &Viendo, motivo: &str) -> El {
    let aparte = reproduccion::se_puede_aparte(v);
    // Lo que se ve de una web puede pedir algo que solo se hace en ella.
    let pagina = v.en_linea.as_ref().map(|e| e.publicacion.pagina.clone());
    // Entonces ir es lo que lo arregla, y volver a intentarlo daría lo mismo.
    let hay_que_ir = pagina.is_some() && undaload_engines::video::hay_que_ir_a_su_web(motivo);
    // Si lo han quitado, ni repetir ni ir: solo queda cerrar.
    let quitado = undaload_engines::video::ya_no_esta(motivo);
    let web = pagina.filter(|_| !quitado).map(|pagina| {
        let boton = Button::new(t!("Abrir su web")).control_size(ControlSize::Large);
        let boton = if hay_que_ir {
            boton.skin(principal(&l.k, &l.tk))
        } else {
            boton
        };
        boton
            .on_press(move |s: &mut State, tx: &mut Tx| {
                reproduccion::salir(s, tx);
                crate::navegador::puente::abrir_web(s, &pagina, tx);
            })
            .build(&l.k)
            .key("web-del-fallo")
    });
    let arregla = arreglar::se_puede(v, motivo).then(|| {
        Button::new(t!("Arreglarlo"))
            .control_size(ControlSize::Large)
            .skin(principal(&l.k, &l.tk))
            .on_press(arreglar::arreglar)
            .build(&l.k)
            .key("arreglar-video")
    });
    let otra = reproduccion::hace_falta_otra(v, motivo).map(|consulta| {
        let boton = Button::new(t!("Buscar otra")).control_size(ControlSize::Large);
        let boton = if arregla.is_some() {
            boton
        } else {
            boton.skin(principal(&l.k, &l.tk))
        };
        boton
            .on_press(move |s: &mut State, tx: &mut Tx| {
                reproduccion::salir(s, tx);
                crate::runtime::buscar_otra(s, &consulta);
            })
            .build(&l.k)
            .key("otra-copia")
    });
    // Abrir otra vez el mismo archivo daría lo mismo: su sitio es para arreglarlo.
    let en_vano = arregla.is_some() || matches!(v.arreglo, Arreglo::Imposible);
    let otra_vez = (!hay_que_ir && !quitado && !en_vano).then(|| {
        let boton = Button::new(t!("Reintentar")).control_size(ControlSize::Large);
        let boton = if otra.is_some() {
            boton
        } else {
            boton.skin(principal(&l.k, &l.tk))
        };
        boton
            .on_press(reproduccion::reintentar)
            .build(&l.k)
            .key("reintentar-video")
    });
    let dentro = col()
        .key("fallo")
        .w_full()
        .h_full()
        .px(24.0)
        .gap(14.0)
        .center()
        .child(tramado(
            s,
            l,
            &icons::grande::ALERTA,
            40.0,
            l.tk.warn,
            (0.5, Agua::De(l.tk.warn)),
            motivo,
        ));
    let dentro = if let Arreglo::Va(a) = &v.arreglo {
        dentro.child(arreglando(s, l, a.va))
    } else {
        dentro
            .child(
                text(motivo)
                    .role("alert")
                    .font(l.k.ty.body_medium)
                    .color(l.tk.tinta[0])
                    .align(Align::Center)
                    .wrap_anywhere()
                    .max_w(440.0),
            )
            .children(arregla.is_some().then(|| que_se_hace(l)))
            .child(
                row()
                    .pt(6.0)
                    .gap(8.0)
                    .flex_wrap()
                    .justify_center()
                    .children(arregla)
                    .children(otra)
                    .children(otra_vez)
                    .children((aparte && !quitado).then(|| {
                        Button::new(t!("Abrir aparte"))
                            .control_size(ControlSize::Large)
                            .on_press(reproduccion::abrir_aparte)
                            .build(&l.k)
                            .label(t!("Abrirlo en su propia ventana"))
                            .key("abrir-aparte")
                    }))
                    .children(web)
                    .child(
                        if quitado {
                            Button::new(t!("Cerrar")).skin(principal(&l.k, &l.tk))
                        } else {
                            Button::new(t!("Cerrar"))
                        }
                        .control_size(ControlSize::Large)
                        .on_press(|s: &mut State, tx: &mut Tx| reproduccion::salir(s, tx))
                        .build(&l.k)
                        .key("cerrar-fallo"),
                    ),
            )
    };
    // Con su fondo: si se corta a medias, detrás sigue el último fotograma.
    el().absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(l.tk.bg[1])
        .child(sobre_el_agua(s, l, dentro))
}

fn cabecera(s: &State, l: &Lienzo, v: &Viendo, margen_botones: f32) -> El {
    // El título de una canción ya está en grande: aquí, de qué es.
    // Con la música, lo que se dice un momento va aquí: abajo taparía la letra o la cola.
    let dicho = v.letrero().filter(|_| v.tema.is_some());
    let titulo = if let Some(dicho) = dicho {
        dicho.to_owned()
    } else if v.es_musica() {
        let album = s.musica.cola.actual().map(|t| t.album.clone());
        album
            .filter(|a| !a.is_empty() && !l.compacto)
            .unwrap_or_else(|| t!("Suena ahora").to_owned())
    } else {
        v.titulo.clone()
    };
    let tema_compacto = v
        .es_musica()
        .then(|| s.musica.cola.actual())
        .flatten()
        .filter(|_| l.compacto && s.musica.panel_abierto && dicho.is_none())
        .filter(|_| super::musica::titulo_en_la_cabecera(l));
    let mut textos = if let Some(t) = tema_compacto {
        let ruta = Some(t.pieza.ruta.as_path());
        row()
            .grow(1.0)
            .min_w(0.0)
            .gap(10.0)
            .items_center()
            .child(super::musica::caratula(s, l, ruta, &t.album, 32.0, 6.0))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(
                        text(t.titulo.clone())
                            .role("heading")
                            .font(l.k.ty.ui_medium)
                            .color(l.tk.tinta[0])
                            .truncate(),
                    )
                    .child(
                        text(t.artista.clone())
                            .font(l.k.ty.text_small)
                            .color(l.tk.tinta[1])
                            .truncate(),
                    ),
            )
    } else {
        col().grow(1.0).min_w(0.0).gap(1.0).child(
            text(titulo)
                .role("heading")
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .truncate(),
        )
    };
    // De lo que no se ha podido abrir solo importa lo que ya se sepa: ni se está viendo ni va a terminar.
    let cuenta = !matches!(v.fase, Fase::Fallo(_)) || s.verificaciones.contains_key(&v.id);
    if let Some(aviso) = reproduccion::aviso_de_analisis(s, &v.id, &v.ruta).filter(|_| cuenta) {
        textos = textos.child(
            text(aviso)
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .truncate(),
        );
    }
    row()
        .key("cabecera-reproductor")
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
        .child(
            boton(
                l,
                &icons::VOLVER,
                if v.es_musica() {
                    t!("Dejarla abajo (Esc)")
                } else {
                    t!("Dejar de ver (Esc)")
                },
            )
            .on_press(|s: &mut State, tx: &mut Tx| reproduccion::salir(s, tx))
            .build(&l.k)
            .key("cerrar-reproductor"),
        )
        .child(textos)
        .children(v.es_musica().then(|| super::musica::de_la_cabecera(s, l)))
        .children(bajarla(s, l, v))
}

/// Lo que se ve sin bajarlo también se puede bajar, sin dejar de verlo.
fn bajarla(s: &State, l: &Lienzo, v: &Viendo) -> Option<El> {
    let p = v.en_linea.as_ref()?.publicacion.clone();
    let tiene = reproduccion::se_tiene(s, &p);
    let nombre = if tiene {
        t!("En Descargas")
    } else if p.directo.is_some() {
        t!("Grabar")
    } else {
        t!("Descargar")
    };
    Some(
        boton(l, &icons::DESCARGA, nombre)
            .disabled(tiene)
            .on_press(move |s: &mut State| reproduccion::bajar(s, &p))
            .build(&l.k)
            .key("bajar-lo-que-se-ve"),
    )
}

fn boton(_: &Lienzo, icono: &'static rune::Icon, nombre: &str) -> IconButton {
    IconButton::new(icono)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .dice(nombre)
}

/// Lo que separa los mandos de la barra.
const HUECO: f32 = 2.0;
/// Lo que ocupa el volumen, con lo que lo separa del botón de silencio.
const VOLUMEN: (f32, f32) = (96.0, 4.0);

/// Los mandos que no caben en la barra: pasan a «Más opciones». Subtítulos y audiodescripción van siempre a un toque, al
/// lado del sonido.
fn los_que_ceden(s: &State, l: &Lienzo, v: &Viendo, libre: f32) -> Vec<Cede> {
    // Lo que mide un botón con esta letra, contando lo que lo separa del siguiente.
    let boton = 28.0 + (l.k.text_scale() - 1.0).max(0.0) * 16.0 + HUECO;
    let en_tele = v.en_la_tele();
    let subtitulos = if v.de(Tipo::Subtitulos).count() > 0 {
        boton + 24.0
    } else if traer::hace_falta(v) {
        boton
    } else {
        0.0
    };
    // La pausa, el silencio y la pantalla completa están siempre.
    let mut fijos = 40.0 + HUECO + boton * 2.0 + subtitulos;
    if v.se_puede_describir() {
        fijos += boton;
    }
    if !l.compacto && reproduccion::sonido(s).is_some() {
        fijos += VOLUMEN.0 + VOLUMEN.1 + HUECO;
    }
    let escrita = reproduccion::velocidad_escrita(reproduccion::velocidad(s));
    let velocidad = 30.0 + l.k.text_size(7.0 * escrita.chars().count() as f32) + HUECO;
    let hay = [
        (Cede::Saltos, boton * 2.0, true),
        (Cede::Siguiente, boton, v.siguiente.is_some()),
        (Cede::Sonidos, boton, elige_sonido(v)),
        (Cede::Velocidad, velocidad, !en_tele),
        (Cede::Tele, boton, v.para_la_tele()),
        (Cede::Flotante, boton, se_sacaria(s, v)),
    ];
    let hay: Vec<(Cede, f32)> = hay
        .into_iter()
        .filter(|(_, _, esta)| *esta)
        .map(|(cual, ancho, _)| (cual, ancho))
        .collect();
    ceder::los_que_ceden(libre, fijos, boton, &hay)
}

/// Hay algo que elegir del sonido. Con una sola pista queda el desfase, que solo se nota con imagen.
fn elige_sonido(v: &Viendo) -> bool {
    match v.de(Tipo::Audio).count() {
        0 => false,
        1 => v.enviable() && !v.en_la_tele(),
        _ => true,
    }
}

/// Se puede sacar a la ventana flotante, o se podría si no se estuviera eligiendo la tele.
fn se_sacaria(s: &State, v: &Viendo) -> bool {
    let eligiendo = v.tele.is_some() && !v.en_la_tele();
    reproduccion::se_puede_sacar(s) || (eligiendo && v.fase == Fase::Abierto && v.enviable())
}

fn controles(s: &State, l: &Lienzo, v: &Viendo, capas: &mut Vec<El>) -> El {
    let ancho = (l.ancho - if l.compacto { 20.0 } else { 40.0 }).min(PANEL);
    // En estrecho, lo justo para que quepa la fila de abajo.
    let lado = if l.compacto { 8.0 } else { 14.0 };
    let fuera = los_que_ceden(s, l, v, ancho - lado * 2.0);
    let cabe = |cual: Cede| !fuera.contains(&cual);
    // Con el panel de la tele abierto, aquí está en pausa hasta que se elija.
    let parado = v.parado();
    let (icono, nombre) = if parado {
        (&icons::SEGUIR, t!("Seguir (espacio)"))
    } else {
        (&icons::PAUSAR, t!("Pausar (espacio)"))
    };
    // En la tele es el suyo, si lo deja mover.
    let sonido = reproduccion::sonido(s);
    let callado = sonido.is_some_and(|(_, callado)| callado);
    let paso = reproduccion::salto(s);
    let mut izquierda = row().gap(HUECO).items_center().child(
        IconButton::new(icono)
            .variant(IconButtonVariant::Neutral)
            .size_px(36.0, 36.0)
            .dice(nombre)
            .on_press(reproduccion::alternar_pausa)
            .build(&l.k)
            .radius(18.0)
            .key("pausa-video")
            .mr(4.0),
    );
    if cabe(Cede::Saltos) {
        izquierda = izquierda
            .child(
                boton(
                    l,
                    &icons::RETROCEDER,
                    &tf!("Retroceder {paso} segundos (←)"),
                )
                .on_press(move |s: &mut State| reproduccion::saltar(s, -paso))
                .build(&l.k)
                .key("retroceder"),
            )
            .child(
                boton(l, &icons::ADELANTAR, &tf!("Adelantar {paso} segundos (→)"))
                    .on_press(move |s: &mut State| reproduccion::saltar(s, paso))
                    .build(&l.k)
                    .key("adelantar"),
            );
    }
    izquierda = izquierda.child(
        boton(
            l,
            if callado {
                &icons::SILENCIO
            } else {
                &icons::VOLUMEN
            },
            if callado {
                t!("Devolver el sonido (M)")
            } else {
                t!("Quitar el sonido (M)")
            },
        )
        .on_press(reproduccion::alternar_silencio)
        .build(&l.k)
        .key("silencio"),
    );
    if let Some((volumen, _)) = sonido.filter(|_| !l.compacto) {
        let volumen = if callado { 0.0 } else { volumen };
        izquierda = izquierda.child(
            // Lo que pasa del cien se dice, pero no cabe: al arrastrarlo se vuelve a lo normal.
            Slider::new("volumen", volumen.min(100.0))
                .control_size(ControlSize::Small)
                .range(0.0..=100.0)
                .keyboard_step(5.0)
                .label(crate::idioma::dicho(if v.en_la_tele() {
                    t!("Volumen de la tele")
                } else {
                    t!("Volumen")
                }))
                .hide_label()
                .value_text(tf!("{volumen:.0} %"))
                .width(VOLUMEN.0)
                .on_change(|s: &mut State, valor: f32, suelta| {
                    reproduccion::poner_volumen(s, f64::from(valor), suelta);
                })
                .build(&l.k)
                .ml(VOLUMEN.1),
        );
    }
    if let Some(siguiente) = v.siguiente.as_ref().filter(|_| cabe(Cede::Siguiente)) {
        izquierda = izquierda.child(
            boton(
                l,
                &icons::SIGUIENTE,
                &tf!("Ver el siguiente (N): {}", siguiente.titulo),
            )
            .on_press(reproduccion::ver_siguiente)
            .build(&l.k)
            .key("siguiente"),
        );
    }
    let mut derecha = row().gap(HUECO).items_center();
    // Mientras se prepara o se elige la tele no se cambia lo que lleva: siguen en su sitio, apagados.
    let en_tele = v.en_la_tele();
    let eligiendo = v.tele.is_some() && !en_tele;
    if elige_sonido(v) && cabe(Cede::Sonidos) {
        derecha = derecha.child(apagado(lista(s, l, v, Lista::Audio, capas), eligiendo));
    }
    if v.se_puede_describir() {
        derecha = derecha.child(apagado(descripcion(l, v), eligiendo));
    }
    if v.de(Tipo::Subtitulos).count() > 0 {
        derecha = derecha.child(apagado(
            con_su_lista(l, v, lista(s, l, v, Lista::Subtitulos, capas)),
            eligiendo,
        ));
    } else if traer::hace_falta(v) {
        // Sin ninguno no hay lista que abrir: se va derecho a buscarlos.
        let dice = if traer::hay_sitios() {
            t!("Buscar subtítulos (S)")
        } else {
            t!("Poner subtítulos (S)")
        };
        derecha = derecha.child(
            boton(l, &icons::SUBTITULOS, dice)
                .on_press(traer::abrir)
                .build(&l.k)
                .key("buscar-subtitulos"),
        );
    }
    // En la tele la velocidad es la suya.
    if !en_tele && cabe(Cede::Velocidad) {
        derecha = derecha.child(apagado(velocidades(s, l, v, capas), eligiendo));
    }
    // Su panel sale aunque el botón no quepa: se abre también desde «Más opciones».
    let de_la_tele = boton_de_la_tele(s, l, v, capas);
    derecha = derecha.children(de_la_tele.filter(|_| cabe(Cede::Tele)));
    if se_sacaria(s, v) && cabe(Cede::Flotante) {
        let sacar = boton(l, &icons::FLOTANTE, t!("Ventana flotante (P)"))
            .on_press(|s: &mut State, tx: &mut Tx| reproduccion::sacar(s, tx))
            .build(&l.k)
            .key("sacar-flotante");
        derecha = derecha.child(apagado(sacar, eligiendo));
    }
    if !fuera.is_empty() {
        derecha = derecha.child(
            boton(l, &icons::MAS_OPCIONES, t!("Más opciones"))
                .on_press(move |s: &mut State, tx: &mut Tx| ceder::abrir(s, &fuera, tx))
                .build(&l.k)
                .key(ceder::BOTON),
        );
    }
    derecha = derecha.child(
        if v.entera.get() {
            boton(l, &icons::REDUCIR, t!("Salir de pantalla completa (F)"))
        } else {
            boton(l, &icons::AMPLIAR, t!("Pantalla completa (F)"))
        }
        .on_press(|s: &mut State, tx: &mut Tx| reproduccion::alternar_pantalla(s, tx))
        .build(&l.k)
        .key("pantalla-completa"),
    );
    let dura = s.preferencias.dice_lo_que_dura;
    v.decir_lo_que_dura(dura);
    cristal(
        l,
        col()
            .w(ancho)
            .px(lado)
            .pt(ARRIBA_DEL_PANEL)
            .pb(8.0)
            .gap(4.0),
    )
    .key("controles")
    .role("toolbar")
    .label(t!("Controles del reproductor"))
    .on_layout_tx(|s: &mut State, [_, arriba, ..]: [f32; 4], tx: &mut Tx| {
        if let Some(v) = &s.viendo {
            v.medir_controles(arriba);
        }
        tx.request_poll();
        tx.live_only();
    })
    // Pulsar en el panel no pausa la imagen que tiene detrás.
    .on_background_press(|_: &mut State| {})
    .child(
        row()
            .w_full()
            .px(6.0)
            .gap(12.0)
            .items_center()
            .child(hora(l, &v.reloj[0], Align::Start))
            .child(
                el().grow(1.0)
                    .min_w(0.0)
                    .child(barra(s, v, l).w_full())
                    .children(previa(l, v)),
            )
            .child(lo_que_queda(l, dura, hora(l, &v.reloj[1], Align::End))),
    )
    .child(
        row()
            .w_full()
            .items_center()
            .child(izquierda)
            .child(el().grow(1.0))
            .child(derecha),
    )
}

/// Pone o quita los subtítulos de un toque, como el del sonido. La lista, para elegir cuáles y cómo, en su punta.
fn con_su_lista(l: &Lienzo, v: &Viendo, lista: El) -> El {
    let puestos = v.con_enteros();
    let nombre = if puestos {
        t!("Quitar los subtítulos (U)")
    } else {
        t!("Poner los subtítulos (U)")
    };
    row()
        .items_center()
        .child(
            boton(l, &icons::SUBTITULOS, nombre)
                .pressed(puestos)
                .on_press(reproduccion::alternar_subtitulos)
                .build(&l.k)
                .key("con-subtitulos"),
        )
        .child(lista)
}

/// Pasa al sonido que cuenta lo que se ve, o vuelve al otro. Solo sale si el vídeo trae los dos.
fn descripcion(l: &Lienzo, v: &Viendo) -> El {
    let puesta = v.descrito();
    let nombre = if puesta {
        t!("Quitar la audiodescripción (D)")
    } else {
        t!("Poner la audiodescripción (D)")
    };
    boton(l, &icons::AUDIODESCRIPCION, nombre)
        .pressed(puesta)
        .on_press(reproduccion::alternar_descripcion)
        .build(&l.k)
        .key("con-descripcion")
}

/// Un mando que ahora no se puede usar pero que no se quita, para que los de al lado no salten.
fn apagado(mando: El, si: bool) -> El {
    if si {
        mando.disabled(true).opacity(0.4)
    } else {
        mando
    }
}

/// El botón de la tele, si hay algo que enviarle. Su panel va en `capas`.
pub(super) fn boton_de_la_tele(
    s: &State,
    l: &Lienzo,
    v: &Viendo,
    capas: &mut Vec<El>,
) -> Option<El> {
    capas.extend(super::tele::panel(s, l, v, ENCIMA));
    let que = match (v.en_la_tele(), v.de_audio) {
        (true, false) => t!("Se está viendo en la tele"),
        (true, true) => t!("Se está oyendo en la tele"),
        (false, false) => t!("Ver en la tele"),
        (false, true) => t!("Oír en la tele o en un altavoz"),
    };
    v.para_la_tele().then(|| {
        boton(l, &icons::TELE, que)
            .pressed(v.tele.is_some())
            .on_press(reproduccion::abrir_panel_tele)
            .build(&l.k)
            .key("boton-tele")
    })
}

/// El tiempo del final de la barra se pulsa: lo que queda o lo que dura.
pub(super) fn lo_que_queda(l: &Lienzo, dura: bool, hora: El) -> El {
    row()
        .key("lo-que-queda")
        .role("button")
        .description(if dura {
            t!("Lo que dura. Pulsa para ver lo que queda")
        } else {
            t!("Lo que queda. Pulsa para ver lo que dura")
        })
        .mx(-4.0)
        .px(4.0)
        .radius(l.tk.r_chip)
        .hover_fill(l.tk.fill[1])
        .press_scale(0.97)
        .on_press(reproduccion::cambiar_el_reloj)
        .child(hora)
}

fn hora(l: &Lienzo, reloj: &rune::LiveText, lado: Align) -> El {
    text(reloj.get().to_string())
        .live_text(reloj)
        .font(l.k.ty.text_small)
        .font_features([(*b"tnum", 1)])
        .color(l.tk.tinta[1])
        .align(lado)
        .w(l.k.text_size(56.0))
}

/// La barra de tiempo: lo visto, lo que ya se ha leído y lo que falta. Se mueve sin volver a montar
/// la pantalla.
fn barra(s: &State, v: &Viendo, l: &Lienzo) -> El {
    let paso = reproduccion::salto(s);
    let dura = v.duracion.unwrap_or(0.0);
    let en = move |x: f32, ancho: f32| {
        f64::from(((x - TIRADOR / 2.0) / (ancho - TIRADOR).max(1.0)).clamp(0.0, 1.0)) * dura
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
    let parte =
        |color: Color, valor: &rune::Live<f32>| carril(color).origin(0.0, 0.5).live_w_frac(valor);
    let mut barra = el()
        .key("barra-tiempo")
        .role("slider")
        .label(t!("Por dónde va"))
        .range_value(v.ahora(), 0.0, dura.max(1e-6))
        .live_range_value(&v.segundo)
        .range_step(paso)
        .focusable(true)
        .h(AGARRE)
        .on_layout(|s: &mut State, [_, _, ancho, _]: [f32; 4]| {
            if let Some(v) = &s.viendo {
                v.barra.set(ancho - TIRADOR);
                v.poner_reloj();
            }
        })
        .child(carril(l.tk.fill[2]))
        .child(parte(
            Color {
                a: 0.30,
                ..l.tk.tinta[0]
            },
            &v.leido,
        ))
        .child(parte(l.tk.accent, &v.visto));
    if dura > 0.0 {
        barra = barra
            .children(trozo(v, l, dura))
            .children(marcas(v, l, dura));
        barra = barra
            .on_step(move |s: &mut State, pasos, _| {
                reproduccion::saltar(s, f64::from(pasos) * paso);
            })
            .on_set_value(|s: &mut State, valor, _| reproduccion::ir_a(s, valor, true))
            .on_pointer_move_local(move |s: &mut State, p: rune::PointerEvent, tx: &mut Tx| {
                // También cuenta como mover el puntero: si no, los controles se irían de debajo.
                if let Some(v) = &s.viendo {
                    v.movido.set(true);
                }
                let segundo = en(p.x, p.w);
                reproduccion::previa::senalar(s, Some(segundo), p.x, tx);
            })
            .on_hover_change(|s: &mut State, dentro, tx: &mut Tx| {
                if !dentro {
                    reproduccion::previa::senalar(s, None, 0.0, tx);
                }
            })
            .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
                let ancho = s.viendo.as_ref().map_or(1.0, |v| v.barra.get() + TIRADOR);
                if !reproduccion::sigue_apretada(s, d.phase == Phase::Down) {
                    return;
                }
                match d.phase {
                    Phase::Down => {
                        d.data = s.viendo.as_ref().map_or(0.0, |v| v.ahora() as f32);
                        reproduccion::arrastrar(s, en(d.x, ancho), false);
                    }
                    Phase::Move => {
                        reproduccion::arrastrar(s, en(d.x, ancho), false);
                        tx.instant();
                    }
                    Phase::Up => {
                        let destino = if d.cancelled() {
                            f64::from(d.data)
                        } else {
                            en(d.x, ancho)
                        };
                        reproduccion::arrastrar(s, destino, true);
                    }
                }
            })
            .child(
                el().absolute(0.0, (AGARRE - TIRADOR) / 2.0)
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
                    )
                    .live_offset(&v.tirador)
                    .a11y_hidden()
                    .inert(),
            );
    }
    barra
}

/// Un sitio de la barra: las dos piezas que lo encierran reparten lo que mide.
fn en_la_barra(parte: f64, dentro: El) -> El {
    let parte = parte.clamp(0.0, 1.0) as f32;
    row()
        .pin(
            Some(TIRADOR / 2.0),
            Some((AGARRE - CARRIL) / 2.0),
            Some(TIRADOR / 2.0),
            None,
        )
        .h(CARRIL)
        .inert()
        .a11y_hidden()
        .child(el().grow(parte).min_w(0.0))
        .child(dentro)
        .child(el().grow(1.0 - parte).min_w(0.0))
}

/// Dónde empieza cada capítulo: un corte en la barra.
fn marcas(v: &Viendo, l: &Lienzo, dura: f64) -> Vec<El> {
    // Con más que estos la barra sería una fila de puntos.
    const CABEN: usize = 60;
    if v.capitulos.len() < 2 || v.capitulos.len() > CABEN {
        return Vec::new();
    }
    let corte = |c: &undaload_reproductor::Capitulo| {
        en_la_barra(
            c.desde / dura,
            el().w(0.0).h(CARRIL).child(
                el().absolute(-1.0, -1.0)
                    .size(2.0, CARRIL + 2.0)
                    .radius(1.0)
                    .fill(l.tk.bg[0].mix(Color::BLACK, 0.4)),
            ),
        )
        .key(format!("corte-{:.0}", c.desde * 10.0))
    };
    let suyos = v
        .capitulos
        .iter()
        .filter(|c| c.desde > 0.5 && c.desde < dura);
    suyos.map(corte).collect()
}

/// El trozo que se repite, o dónde empieza el que se está marcando.
fn trozo(v: &Viendo, l: &Lienzo, dura: f64) -> Option<El> {
    let (desde, hasta) = match v.repite {
        repetir::Repite::Trozo(desde, hasta) => (desde, hasta),
        repetir::Repite::Desde(desde) => (desde, desde),
        repetir::Repite::No | repetir::Repite::Entero => return None,
    };
    let partes = [desde / dura, (hasta - desde) / dura, 1.0 - hasta / dura]
        .map(|p| p.clamp(0.0, 1.0) as f32);
    let punta = || {
        el().w(0.0).child(
            el().absolute(-1.5, -5.0)
                .size(3.0, CARRIL + 10.0)
                .radius(1.5)
                .fill(l.tk.warn),
        )
    };
    Some(
        row()
            .key("trozo-que-se-repite")
            .pin(
                Some(TIRADOR / 2.0),
                Some((AGARRE - CARRIL) / 2.0),
                Some(TIRADOR / 2.0),
                None,
            )
            .h(CARRIL)
            .inert()
            .a11y_hidden()
            .child(el().grow(partes[0]).min_w(0.0))
            .child(punta())
            .child(
                el().grow(partes[1])
                    .min_w(0.0)
                    .h(CARRIL)
                    .fill(l.tk.warn.alpha(0.55)),
            )
            .child(punta())
            .child(el().grow(partes[2]).min_w(0.0)),
    )
}

/// Lo que hay donde señala el puntero: su fotograma, si se puede, y siempre su tiempo. No recibe el
/// puntero: quien lo lleva está en la barra.
fn previa(l: &Lienzo, v: &Viendo) -> Option<El> {
    let p = &v.previa;
    p.senalado?;
    let imagen = p.imagen();
    let [ancho, alto] = reproduccion::previa::medida(v.proporcion_util().into());
    let capitulo = p
        .senalado
        .and_then(|t| capitulos::en(&v.capitulos, t))
        .map(|i| capitulos::nombre(v, i));
    let mut pieza = col()
        .w(if imagen.is_some() || capitulo.is_some() {
            ancho
        } else {
            56.0
        })
        .gap(5.0)
        .items_center();
    if let Some(imagen) = imagen {
        pieza = pieza.child(
            el().key("previa-imagen")
                .w(ancho)
                .h(alto)
                .radius(l.tk.r_ctl)
                .fill(Color::BLACK)
                .border(
                    1.0,
                    Color {
                        a: 0.28,
                        ..Color::WHITE
                    },
                )
                .shadow(
                    6.0,
                    18.0,
                    Color {
                        a: 0.5,
                        ..Color::BLACK
                    },
                )
                .native_surface(imagen, SurfaceFit::Fit)
                .transition(Transition::opacity()),
        );
    }
    if let Some(capitulo) = capitulo {
        pieza = pieza.child(
            text(capitulo)
                .key("previa-capitulo")
                .font(l.k.ty.text_small_medium)
                .color(Color::WHITE)
                .align(Align::Center)
                .px(8.0)
                .py(2.0)
                .max_w(ancho)
                .radius(l.tk.r_chip)
                .fill(Color {
                    a: 0.72,
                    ..Color::BLACK
                })
                .truncate(),
        );
    }
    let pieza = pieza.child(
        text(p.reloj.get().to_string())
            .key("previa-hora")
            .live_text(&p.reloj)
            .font(l.k.ty.text_small_medium)
            .font_features([(*b"tnum", 1)])
            .color(Color::WHITE)
            .align(Align::Center)
            .px(7.0)
            .py(2.0)
            .min_w(l.k.text_size(48.0))
            .radius(l.tk.r_chip)
            .fill(Color {
                a: 0.72,
                ..Color::BLACK
            }),
    );
    Some(
        // Un punto en el principio de la barra: lo de dentro va centrado sobre él y se mueve solo.
        el().key("previa")
            .pin(
                Some(0.0),
                None,
                None,
                Some(AGARRE + ARRIBA_DEL_PANEL + SOBRE_EL_PANEL),
            )
            .w(0.0)
            .inert()
            .a11y_hidden()
            .live_offset(&p.donde)
            .child(
                row()
                    .pin(Some(-ancho / 2.0), None, None, Some(0.0))
                    .w(ancho)
                    .justify_center()
                    .child(pieza),
            ),
    )
}

/// Abre o cierra una de las listas.
fn alternar_lista(s: &mut State, tx: &mut Tx, cual: Lista, clave: &str) {
    let Some(v) = &mut s.viendo else { return };
    v.lista = (v.lista != Some(cual)).then_some(cual);
    if v.lista.is_some() {
        entrar_en_la_lista(tx, clave);
    }
}

/// Botón que dice a qué velocidad se ve y despliega las demás.
fn velocidades(s: &State, l: &Lienzo, v: &Viendo, capas: &mut Vec<El>) -> El {
    const CUAL: Lista = Lista::Velocidad;
    let actual = reproduccion::velocidad(s);
    let escrita = reproduccion::velocidad_escrita(actual);
    let abrir = Button::new(crate::idioma::dicho(escrita.clone()))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .build(&l.k)
        .label(crate::idioma::dicho(tf!("Velocidad: {escrita} (, y .)")))
        .help(t!("Velocidad (, y .)"))
        .font_features([(*b"tnum", 1)]);
    let mut menu = Menu::new("velocidad")
        .label(t!("Velocidad"))
        .trigger(abrir)
        .placement(Placement::TopEnd)
        .gutter(ENCIMA)
        .min_width(132.0)
        .open(v.lista == Some(CUAL))
        .modal(false)
        .on_toggle_tx(|s: &mut State, tx: &mut Tx| alternar_lista(s, tx, CUAL, "velocidad"))
        .on_close(|s: &mut State| {
            if let Some(v) = &mut s.viendo {
                v.lista = None;
            }
        });
    for velocidad in reproduccion::VELOCIDADES {
        let nombre = reproduccion::velocidad_escrita(velocidad);
        menu = menu.item(
            MenuItem::new(if velocidad == 1.0 {
                tf!("{nombre} · normal")
            } else {
                nombre.clone()
            })
            .key(format!("velocidad-{nombre}"))
            .radio((velocidad - actual).abs() < 0.01)
            .on_select(move |s: &mut State| reproduccion::poner_velocidad(s, velocidad)),
        );
    }
    desplegar(l, capas, HACIA_ARRIBA, |k, capas| menu.build(k, capas))
}

/// Botón que despliega las pistas de un tipo.
fn lista(s: &State, l: &Lienzo, v: &Viendo, cual: Lista, capas: &mut Vec<El>) -> El {
    let (clave, icono, nombre, tipo) = match cual {
        Lista::Audio => (
            "pistas-audio",
            &icons::PISTAS,
            t!("Sonido (A)"),
            Tipo::Audio,
        ),
        Lista::Subtitulos => (
            "pistas-subtitulos",
            &icons::PUNTA_ARRIBA,
            t!("Subtítulos (S)"),
            Tipo::Subtitulos,
        ),
        Lista::Velocidad => return velocidades(s, l, v, capas),
    };
    let abrir = if cual == Lista::Subtitulos {
        // Pegada a su botón: 24 puntos de ancho, que es lo menos que se acierta a pulsar.
        boton(l, icono, nombre).size_px(24.0, 30.0).build(&l.k)
    } else {
        boton(l, icono, nombre).build(&l.k)
    };
    let mut menu = Menu::new(clave)
        .label(crate::idioma::dicho(nombre))
        .trigger(abrir)
        .placement(Placement::TopEnd)
        .gutter(ENCIMA)
        .min_width(224.0)
        .max_width(340.0)
        .open(v.lista == Some(cual))
        // Modal dejaría a un lector de pantalla sin los demás controles y sin cómo cerrarlo.
        .modal(false)
        .on_toggle_tx(move |s: &mut State, tx: &mut Tx| alternar_lista(s, tx, cual, clave))
        .on_close(|s: &mut State| {
            if let Some(v) = &mut s.viendo {
                v.lista = None;
            }
        });
    if cual == Lista::Subtitulos {
        menu = menu.item(
            MenuItem::new(t!("Sin subtítulos"))
                .key("ningunos")
                .radio(!v.de(tipo).any(|p| p.puesta))
                .on_select(move |s: &mut State| reproduccion::elegir_pista(s, tipo, None)),
        );
    }
    for (p, nombre) in nombradas(v, tipo, &s.cine.idiomas) {
        let id = p.id;
        menu = menu.item(
            MenuItem::new(nombre)
                .key(format!("pista-{id}"))
                .radio(p.puesta)
                .on_select(move |s: &mut State| reproduccion::elegir_pista(s, tipo, Some(id))),
        );
    }
    if cual == Lista::Audio && ajenos::se_puede(v) {
        menu = menu.item(
            MenuItem::new(t!("De otro archivo…"))
                .key("sonido-de-otro")
                .on_select_tx(|s: &mut State, tx: &mut Tx| ajenos::elegir(s, Tipo::Audio, tx)),
        );
    }
    if cual == Lista::Audio && !v.en_la_tele() {
        menu = para_oir_mejor(s, v, menu);
        menu = por_donde_suena(s, menu);
    }
    if cual == Lista::Subtitulos && !v.en_la_tele() && v.de(tipo).count() > 1 {
        menu = menu.item(segundos(s, v));
    }
    if cual == Lista::Subtitulos && traer::hay_sitios() && traer::se_puede(v) {
        menu = menu.item(
            MenuItem::new(t!("Buscar otros…"))
                .key("buscar-subtitulos")
                .on_select(traer::abrir),
        );
    }
    if cual == Lista::Subtitulos && ajenos::se_puede(v) {
        menu = menu.item(
            MenuItem::new(t!("De otro archivo…"))
                .key("subtitulos-de-otro")
                .on_select_tx(|s: &mut State, tx: &mut Tx| ajenos::elegir(s, Tipo::Subtitulos, tx)),
        );
    }
    if cual == Lista::Audio && v.enviable() && !v.en_la_tele() {
        menu = menu.separator().custom(regla(
            l,
            t!("Desfase"),
            reproduccion::desfase_escrito(reproduccion::desfase(s)),
            boton(l, &icons::MENOS, t!("Adelantar el sonido (G)"))
                .on_press(|s: &mut State| reproduccion::mover_desfase(s, -PASO_DESFASE)),
            boton(l, &icons::MAS, t!("Retrasar el sonido (H)"))
                .on_press(|s: &mut State| reproduccion::mover_desfase(s, PASO_DESFASE)),
        ));
        if let Some(salida) = &s.salidas.actual {
            menu = menu.custom(
                text(tf!("Se recuerda para «{}»", salida.nombre))
                    .key("salida-de-audio")
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .px(14.0)
                    .pb(6.0)
                    .wrap()
                    .max_lines(2),
            );
        }
    }
    if cual == Lista::Subtitulos && v.con_subtitulos() {
        let tamano = reproduccion::tamano(s);
        menu = menu.separator().custom(regla(
            l,
            t!("Salen"),
            reproduccion::retraso_escrito(v.retraso),
            boton(l, &icons::MENOS, t!("Adelantar los subtítulos (Z)"))
                .on_press(|s: &mut State| reproduccion::mover_subtitulos(s, -PASO_RETRASO)),
            boton(l, &icons::MAS, t!("Retrasar los subtítulos (X)"))
                .on_press(|s: &mut State| reproduccion::mover_subtitulos(s, PASO_RETRASO)),
        ));
        if traer::se_ajustan(s, v) {
            menu = menu.item(
                MenuItem::new(t!("Ponerlos a su hora por el sonido"))
                    .key("ajustar-subtitulos")
                    .on_select(traer::ajustar),
            );
        }
        // En la tele, el tamaño es cosa de la tele.
        if !v.en_la_tele() {
            menu = menu.custom(regla(
                l,
                t!("Tamaño"),
                tf!("{tamano:.0} %"),
                boton(l, &icons::MENOS, t!("Subtítulos más pequeños"))
                    .disabled(tamano <= *TAMANOS.start())
                    .on_press(|s: &mut State| reproduccion::cambiar_tamano(s, -PASO_TAMANO)),
                boton(l, &icons::MAS, t!("Subtítulos más grandes"))
                    .disabled(tamano >= *TAMANOS.end())
                    .on_press(|s: &mut State| reproduccion::cambiar_tamano(s, PASO_TAMANO)),
            ));
            if ajenos::mal_escritos(v).is_some() && ajenos::se_puede(v) {
                menu = menu.item(
                    MenuItem::new(t!("Si salen letras raras…"))
                        .key("letras-de-subtitulos")
                        .on_select_tx(move |s: &mut State, tx: &mut Tx| {
                            ajenos::elegir_letras(s, format!("{clave}-trigger"), tx);
                        }),
                );
            }
            menu = menu.item(
                MenuItem::new(t!("Cómo se leen…"))
                    .key("como-se-leen")
                    .on_select(aspecto::abrir),
            );
        }
    }
    desplegar(l, capas, HACIA_ARRIBA, |k, capas| menu.build(k, capas))
}

/// Lo que se le puede hacer al sonido. Son de poner y quitar: la lista no se cierra.
fn para_oir_mejor(s: &State, v: &Viendo, menu: Menu) -> Menu {
    let g = &s.preferencias.cine;
    if !v.enviable() {
        return menu;
    }
    let una = |clave: &'static str, nombre: &'static str, puesta: bool, hacer: fn(&mut State)| {
        MenuItem::new(nombre)
            .key(clave)
            .checked(puesta)
            .close_on_select(false)
            .on_select(hacer)
    };
    menu.separator()
        .item(
            una(
                "voces-claras",
                t!("Voces más claras"),
                g.voces.claras,
                |s| {
                    revelado::alternar_voces(s, Voz::Claras);
                },
            )
            .disabled(g.sin_tocar),
        )
        .item(
            una(
                "de-noche",
                t!("Volumen parejo, para la noche"),
                g.voces.noche,
                |s| {
                    revelado::alternar_voces(s, Voz::Noche);
                },
            )
            .disabled(g.sin_tocar),
        )
        .item(una(
            "sin-tocar",
            t!("Directo al amplificador, sin tocarlo"),
            g.sin_tocar,
            revelado::alternar_sin_tocar,
        ))
}

/// Las salidas de sonido de este Mac, si hay más de una o la elegida no está.
fn por_donde_suena(s: &State, mut menu: Menu) -> Menu {
    let todas = &s.salidas.todas;
    let elegida = s.preferencias.cine.salida.as_ref();
    if todas.len() < 2 && elegida.is_none() {
        return menu;
    }
    menu = menu.separator().group_label(t!("Suena por")).item(
        MenuItem::new(t!("Por donde suene el Mac"))
            .key("salida-del-mac")
            .radio(elegida.is_none())
            .on_select(|s: &mut State| salidas::elegir(s, None)),
    );
    for x in todas {
        let id = x.id.clone();
        menu = menu.item(
            MenuItem::new(x.nombre.clone())
                .key(format!("salida-{}", x.id))
                .radio(elegida.is_some_and(|e| e.id == x.id))
                .on_select(move |s: &mut State| salidas::elegir(s, Some(&id))),
        );
    }
    if let Some(ausente) = salidas::ausente(s) {
        menu = menu.item(
            MenuItem::new(tf!("{ausente}, que ahora no está"))
                .key("salida-ausente")
                .radio(true)
                .disabled(true),
        );
    }
    menu
}

/// Otros subtítulos a la vez, arriba.
fn segundos(s: &State, v: &Viendo) -> MenuItem {
    let puestos = v.pistas.iter().find(|p| p.segunda).map(|p| p.id);
    let entrada = |i: MenuItem| MenuEntry::Item(Box::new(i));
    let mut suyos = vec![entrada(
        MenuItem::new(t!("Ninguno"))
            .key("segundos-ninguno")
            .radio(puestos.is_none())
            .on_select(|s: &mut State| aspecto::elegir_segundo(s, None)),
    )];
    for (p, nombre) in aspecto::para_segundos(v, &s.cine.idiomas) {
        let id = p.id;
        suyos.push(entrada(
            MenuItem::new(nombre)
                .key(format!("segundos-{id}"))
                .radio(puestos == Some(id))
                .on_select(move |s: &mut State| aspecto::elegir_segundo(s, Some(id))),
        ));
    }
    MenuItem::new(t!("Otros a la vez, arriba"))
        .key("segundos")
        .submenu_entries(suyos)
}

/// Fila de la lista con un valor que se sube y se baja.
fn regla(l: &Lienzo, que: &str, valor: String, menos: IconButton, mas: IconButton) -> El {
    row()
        .key(format!("regla-{que}"))
        .role("group")
        .label(crate::idioma::dicho(format!("{que}: {valor}")))
        .w_full()
        .pl(12.0)
        .pr(4.0)
        .gap(6.0)
        .items_center()
        .child(
            text(que.to_owned())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .grow(1.0),
        )
        .child(
            menos
                .control_size(ControlSize::Regular)
                .build(&l.k)
                .key(format!("{que}-menos")),
        )
        .child(
            text(valor)
                .font(l.k.ty.ui)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[0])
                .align(Align::Center)
                .w(l.k.text_size(76.0)),
        )
        .child(
            mas.control_size(ControlSize::Regular)
                .build(&l.k)
                .key(format!("{que}-mas")),
        )
}
