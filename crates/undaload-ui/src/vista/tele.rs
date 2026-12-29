//! Lo de la tele en el reproductor: la lista para elegirla, cómo va el envío, lo que queda aquí mientras se
//! ve allí y qué hacer si deja de estar.

use crate::idioma::text;
use rune::{Align, Color, El, ScrollSpec, Side, TextStyle, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize};
use undaload_engines::tele::{Clase, Fase as FaseDeTele, Hallazgo, Tele, Traba};

use super::Lienzo;
use super::marea::olita;
use super::musica::{BARRA, boton, recoge_clics};
use super::piezas::{cristal, principal};
use super::trama::{Agua, tramado};
use super::vidrio::de_vidrio;
use crate::icons;
use crate::reproduccion::{self, Aparato, Buscando, FaseTele, Viendo};
use crate::state::State;

const PANEL: f32 = 320.0;
/// Alto de la lista antes de tener que desplazarla: cinco filas y media, para que se note que hay más.
const LISTA: f32 = 286.0;
const FILA: f32 = 52.0;
/// Lo que entra el texto, para caer a plomo con el de las filas, que se iluminan enteras.
const MARGEN: f32 = 10.0;

fn titulo(l: &Lienzo, que: &str) -> El {
    text(que.to_owned())
        .role("heading")
        .font(l.k.ty.ui_medium)
        .color(l.tk.tinta[0])
        .wrap()
        .px(MARGEN)
}

fn nota(l: &Lienzo, que: &str) -> El {
    text(que.to_owned())
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[1])
        .wrap()
        .px(MARGEN)
}

/// Algo que tarda, con la ola en marcha.
fn en_marcha(l: &Lienzo, que: &str) -> El {
    row()
        .w_full()
        .pl(MARGEN)
        .items_center()
        .live_region(rune::LiveRegion::Polite)
        .child(olita(l))
        .child(titulo(l, que).shrink())
}

/// Un botón de texto a lo ancho del panel.
fn secundario(l: &Lienzo, clave: &'static str, que: &str, hacer: fn(&mut State)) -> El {
    Button::new(crate::idioma::dicho(que.to_owned()))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .on_press(hacer)
        .build(&l.k)
        .key(clave)
        .w_full()
}

fn lleno(l: &Lienzo, clave: &'static str, que: &str, hacer: fn(&mut State)) -> El {
    Button::new(crate::idioma::dicho(que.to_owned()))
        .control_size(ControlSize::Large)
        .skin(principal(&l.k, &l.tk))
        .on_press(hacer)
        .build(&l.k)
        .key(clave)
}

/// El panel que cuelga del botón de la tele, si está abierto.
pub fn panel(s: &State, l: &Lienzo, v: &Viendo, encima: f32) -> Option<El> {
    if !v.panel_tele {
        return None;
    }
    let mut cuerpo = col().w_full().gap(8.0);
    match (&v.tele, &v.busca) {
        (_, Some(b)) if b.por_explicar => cuerpo = explicar(l, cuerpo),
        (Some(t), b) => {
            cuerpo = match (&t.aparato, t.fase) {
                (Some(a), FaseTele::Viendose) => en_marcha_alli(l, v, a, cuerpo),
                (Some(a), _) => preparando(l, v, a, cuerpo),
                (None, _) => de_apple(l, v, cuerpo),
            };
            if let Some(b) = b {
                cuerpo = cuerpo
                    .child(titulo(l, t!("Cambiar a otra")).pt(6.0))
                    .child(lista(s, l, v, b));
            }
        }
        (None, Some(b)) => {
            let pregunta = if v.enviable() {
                t!("¿Dónde quieres verlo?")
            } else {
                t!("¿Dónde quieres oírlo?")
            };
            cuerpo = cuerpo.child(titulo(l, pregunta)).child(lista(s, l, v, b));
        }
        (None, None) => return None,
    }
    let ancho = PANEL.min(l.ancho - 20.0);
    Some(
        cristal(l, col().w(ancho).px(8.0).py(14.0))
            .key("panel-tele")
            .role("dialog")
            .label(t!("Ver en la tele"))
            .anchored("boton-tele", Side::Top, Align::End, encima)
            .modal(true, reproduccion::cerrar_panel_tele)
            .child(cuerpo),
    )
}

/// Antes de que macOS pregunte por la red local, para qué es.
fn explicar(l: &Lienzo, cuerpo: El) -> El {
    cuerpo
        .child(titulo(l, t!("Vamos a buscar tu tele")))
        .child(nota(
            l,
            t!("macOS te preguntará si Undaload puede usar la red local: di que sí. Es para encontrar las \
             teles y los altavoces de casa, y solo se busca mientras tengas esto abierto."),
        ))
        .child(
            lleno(l, "buscar-teles", t!("Buscar teles"), reproduccion::buscar_teles)
                .w_full()
                .mt(4.0),
        )
}

/// La única lista: las que se han encontrado y, al final, la puerta a la de macOS.
fn lista(s: &State, l: &Lienzo, v: &Viendo, b: &Buscando) -> El {
    let h = &b.hallazgo;
    let puesta = v.aparato().map(|a| a.tele.id.as_str());
    let filas = h
        .teles
        .iter()
        .map(|t| fila_de_tele(l, t, puesta == Some(t.id.as_str())));
    let mut pieza = col().w_full().gap(8.0);
    if !h.teles.is_empty() {
        pieza = pieza.child(
            col()
                .key("teles")
                .role("list")
                .label(t!("Teles y altavoces de casa"))
                .w_full()
                .max_h(LISTA)
                .scroll(ScrollSpec::default())
                .scroll_edge_fade(20.0)
                .children(filas),
        );
    }
    if let Some(traba) = h.traba {
        let (que, como) = reproduccion::por_que_no(traba);
        pieza = pieza.child(titulo(l, que)).child(nota(l, como));
        if traba == Traba::SinPermiso {
            pieza = pieza.child(
                lleno(
                    l,
                    "permiso-red",
                    t!("Abrir Ajustes"),
                    reproduccion::dar_permiso,
                )
                .w_full(),
            );
        }
    } else if !h.asentada {
        pieza = pieza.child(en_marcha(l, t!("Buscando en tu red")));
    } else if h.teles.is_empty() {
        pieza = pieza.child(ninguna(s, l, h));
    }
    // A las de Apple solo se les puede enviar vídeo.
    if v.enviable() {
        if !h.teles.is_empty() {
            pieza = pieza.child(crate::vista::piezas::linea(l));
        }
        pieza = pieza.child(fila(
            l,
            "tele-apple",
            &icons::TELE,
            t!("Apple TV y otras"),
            &if h.de_apple.is_empty() {
                t!("Se eligen en la lista de macOS").to_owned()
            } else {
                h.de_apple.join(", ")
            },
            false,
            reproduccion::elegir_de_apple,
        ));
    }
    pieza
}

fn ninguna(s: &State, l: &Lienzo, h: &Hallazgo) -> El {
    let ayuda = if s.preferencias.interfaz.is_empty() {
        t!(
            "Enciende la tele y ponla en la misma wifi que este Mac. Si acaba de encenderse, puede tardar un \
         poco: sigo buscando."
        )
    } else {
        *reproduccion::CON_VPN
    };
    let que = if h.de_apple.is_empty() {
        t!("No aparece ninguna tele")
    } else {
        t!("Solo aparecen las de Apple")
    };
    col()
        .w_full()
        .gap(4.0)
        .live_region(rune::LiveRegion::Polite)
        .child(titulo(l, que))
        .child(nota(l, ayuda))
}

fn fila_de_tele(l: &Lienzo, t: &Tele, puesta: bool) -> El {
    let nombre = reproduccion::nombre_de_tele(t);
    let detalle = if puesta {
        t!("Se está viendo aquí").to_owned()
    } else {
        nombre.detalle
    };
    let icono = match t.clase {
        Clase::Tele => &icons::TELE,
        Clase::Altavoz => &icons::VOLUMEN,
    };
    let esta = t.clone();
    fila(
        l,
        &format!("tele-{}", t.id),
        icono,
        &nombre.titulo,
        &detalle,
        puesta,
        move |s: &mut State| {
            if !puesta {
                reproduccion::elegir_tele(s, esta.clone());
            }
        },
    )
}

fn fila(
    l: &Lienzo,
    clave: &str,
    icono: &'static rune::Icon,
    que: &str,
    detalle: &str,
    puesta: bool,
    hacer: impl Fn(&mut State) + 'static,
) -> El {
    let mut textos = col().grow(1.0).min_w(0.0).gap(1.0).child(
        text(que.to_owned())
            .font(l.k.ty.ui_medium)
            .color(l.tk.tinta[0])
            .truncate(),
    );
    if !detalle.is_empty() {
        textos = textos.child(
            text(detalle.to_owned())
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .truncate(),
        );
    }
    let dicho = if detalle.is_empty() {
        que.to_owned()
    } else {
        format!("{que}, {detalle}")
    };
    row()
        .key(clave.to_owned())
        .role("button")
        .label(crate::idioma::dicho(dicho))
        .w_full()
        .min_h(FILA)
        .px(MARGEN)
        .gap(12.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[1])
        .focusable(true)
        .focus_ring(2.0, 0.0, l.tk.accent)
        .on_press(hacer)
        .child(icon(icono, 20.0).color(if puesta { l.tk.accent } else { l.tk.tinta[1] }))
        .child(textos.inert())
        .children(puesta.then(|| icon(&icons::HECHO, 16.0).color(l.tk.accent)))
}

/// La que se ha elegido todavía no lo enseña.
fn preparando(l: &Lienzo, v: &Viendo, a: &Aparato, cuerpo: El) -> El {
    let nombre = reproduccion::nombre_de_tele(&a.tele).en_frase;
    let (que, ademas) = if a.estado.fase == FaseDeTele::Conectando {
        (
            tf!("Llamando a {nombre}"),
            t!("Si estaba apagada, puede tardar en encenderse."),
        )
    } else if a.convierte {
        (
            t!("Convirtiéndolo para esta tele").to_owned(),
            t!("Tal cual no lo abre. Tarda unos segundos en empezar."),
        )
    } else {
        (
            tf!("Preparándolo para {nombre}"),
            t!("Tarda unos segundos."),
        )
    };
    cuerpo
        .child(en_marcha(l, &que))
        .child(nota(l, ademas))
        .children(subtitulos(l, v))
        .child(secundario(
            l,
            "cancelar-tele",
            t!("Verlo aquí"),
            reproduccion::cerrar_panel_tele,
        ))
}

/// Ya se ve allí, y se ha vuelto a abrir el panel.
fn en_marcha_alli(l: &Lienzo, v: &Viendo, a: &Aparato, cuerpo: El) -> El {
    let mut cuerpo = cuerpo.child(titulo(l, &donde_se_ve(v)));
    cuerpo = cuerpo.children(subtitulos(l, v));
    if a.puede_convertir_mas() {
        let que = if v.enviable() {
            t!("No se ve bien allí")
        } else {
            t!("No se oye bien allí")
        };
        cuerpo = cuerpo.child(fila(
            l,
            "no-se-ve-bien",
            &icons::ALERTA,
            que,
            t!("Se le da convertido"),
            false,
            reproduccion::no_se_ve_bien,
        ));
    }
    if a.puede_pintar() {
        cuerpo = cuerpo.child(fila(
            l,
            "no-salen-subtitulos",
            &icons::SUBTITULOS,
            t!("No salen los subtítulos"),
            t!("Se pintan en la imagen"),
            false,
            reproduccion::no_salen_los_subtitulos,
        ));
    }
    cuerpo
}

/// Qué pasa con los subtítulos que se habían puesto, si no van.
fn subtitulos(l: &Lienzo, v: &Viendo) -> Option<El> {
    let t = v.tele.as_ref()?;
    let que = if t.subtitulos_luego {
        t!(
            "Estos subtítulos van dentro del archivo: saldrán en esta tele cuando se haya descargado entero."
        )
    } else if t.subtitulos_lentos {
        t!("Sacar estos subtítulos del archivo tarda demasiado en ese disco: allí se ve sin ellos.")
    } else if t.sin_subtitulos {
        t!("Estos subtítulos no se pueden enviar: allí se ve sin ellos. Prueba con otros.")
    } else {
        return None;
    };
    Some(nota(l, que))
}

/// Las de Apple: el botón es el del sistema, que va encima, transparente y del mismo tamaño. Es quien recibe
/// la pulsación, porque solo macOS sabe cuáles hay.
fn de_apple(l: &Lienzo, v: &Viendo, cuerpo: El) -> El {
    let Some(t) = &v.tele else { return cuerpo };
    let elegir = |que: &str| {
        let mut boton = el()
            .key("elegir-tele")
            .label(crate::idioma::dicho(que.to_owned()))
            .w_full()
            .h(l.k.text_size(36.0))
            .radius(l.tk.r_ctl)
            .fill(l.tk.accent_fill)
            .center()
            .child(
                row()
                    .gap(8.0)
                    .items_center()
                    .inert()
                    .child(icon(&icons::TELE, 18.0).color(Color::WHITE))
                    .child(
                        text(que.to_owned())
                            .font(l.k.ty.ui_medium)
                            .color(Color::WHITE),
                    ),
            );
        if let Some((selector, _)) = &t.sistema {
            boton = boton.native_view(selector.hueco());
        }
        boton
    };
    match t.fase {
        FaseTele::Preparando => cuerpo
            .child(en_marcha(l, t!("Preparándolo para la tele")))
            .child(nota(l, t!("Tarda unos segundos."))),
        FaseTele::Eligiendo => {
            let cuerpo = cuerpo.child(elegir(t!("Elegir tele"))).child(nota(
                l,
                t!("Se abre la lista de macOS. La que elijas solo puede pedir este archivo, y solo mientras lo \
                 envíes."),
            ));
            if v.con_subtitulos() && !t.sin_subtitulos {
                cuerpo.child(nota(l, t!("Lleva los subtítulos que has puesto.")))
            } else {
                cuerpo.children(subtitulos(l, v))
            }
        }
        FaseTele::Viendose => cuerpo
            .child(titulo(l, t!("Se ve en la tele")))
            .child(elegir(t!("Cambiar en la lista de macOS"))),
    }
}

/// «Se está viendo en la tele del salón».
fn donde_se_ve(v: &Viendo) -> String {
    let verbo = if v.enviable() {
        t!("viendo")
    } else {
        t!("oyendo")
    };
    let donde = v.aparato().map_or_else(
        || t!("la tele").to_owned(),
        |a| reproduccion::nombre_de_tele(&a.tele).en_frase,
    );
    tf!("Se está {verbo} en {donde}")
}

/// ¿Se está haciendo otra cosa mientras se ve en la tele?
pub(super) fn con_barra(s: &State) -> bool {
    let video = s.viendo.as_ref().is_some_and(|v| !v.es_musica());
    s.cine.recogida && video && s.flotante.is_none() && !super::tapada(s)
}

/// La barra de abajo de lo que se ve en la tele, donde va la de la música: qué es, dónde se ve, y cómo pararlo o volver.
pub(super) fn barra(s: &State, l: &Lienzo, abajo: f32) -> Option<El> {
    let v = s.viendo.as_ref().filter(|_| con_barra(s))?;
    let lv = &l.en_vidrio();
    let titulo = v.titulo.clone();
    let donde = v
        .corte
        .as_ref()
        .map_or_else(|| donde_se_ve(v), |c| c.que.clone());
    let quien = col()
        .min_w(0.0)
        .grow(1.0)
        .gap(1.0)
        .child(
            text(titulo.clone())
                .font(lv.k.ty.ui_medium)
                .color(lv.tk.tinta[0])
                .truncate(),
        )
        .child(
            text(donde.clone())
                .key("donde-se-ve")
                .font(lv.k.ty.text_small)
                .color(lv.tk.tinta[1])
                .live_region(rune::LiveRegion::Polite)
                .truncate(),
        );
    let abrir = row()
        .key("abrir-tele")
        .role("button")
        .label(crate::idioma::dicho(tf!("{titulo} {}. Ampliar", donde)))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .gap(11.0)
        .items_center()
        .radius(lv.tk.r_ctl)
        .on_press(reproduccion::volver_a_ella)
        .child(icon(&icons::TELE, 22.0).color(lv.tk.accent).mx(8.0).inert())
        .child(quien);
    // Cortada, seguir es verlo aquí: hay que tenerlo delante.
    let pausa = v.en_la_tele().then(|| {
        let (icono, nombre) = if v.pausa {
            (&icons::SEGUIR, tf!("Seguir con {titulo} en la tele"))
        } else {
            (&icons::PAUSAR, tf!("Pausar {titulo} en la tele"))
        };
        boton(icono, nombre)
            .on_press(reproduccion::alternar_pausa)
            .build(&lv.k)
            .key("pausa-tele")
    });
    let ancho = (l.panel - if l.compacto { 16.0 } else { 36.0 }).min(BARRA[0]);
    let fila = row()
        .w(ancho)
        .h(lv.k.text_size(BARRA[1]))
        .pl(9.0)
        .pr(8.0)
        .gap(8.0)
        .items_center()
        .child(recoge_clics())
        .child(abrir)
        .children(pausa)
        .child(
            boton(&icons::QUITAR, t!("Dejar de ver"))
                .on_press(reproduccion::cerrar)
                .build(&lv.k)
                .key("cerrar-tele"),
        );
    Some(
        de_vidrio(lv, 16.0, fila)
            .key("barra-tele")
            .role("region")
            .label(crate::idioma::dicho(titulo))
            .pin(None, None, Some(super::musica::borde(l)), Some(abajo)),
    )
}

/// Se ve en la tele: aquí queda con qué se maneja y cómo volver.
pub fn fuera(s: &State, l: &Lienzo, v: &Viendo) -> El {
    let con_volumen = v.aparato().is_some_and(|a| a.estado.volumen.is_some());
    let altavoz = v.aparato().is_some_and(|a| a.tele.clase == Clase::Altavoz);
    let espera = v.aparato().is_some_and(|a| a.estado.esperando) && !v.pausa;
    let que = if espera {
        t!("Esperando a que le llegue lo que sigue.")
    } else if con_volumen {
        t!("Desde aquí puedes pausar, adelantar y cambiar el volumen.")
    } else {
        t!("Desde aquí puedes pausar y adelantar; el volumen, con el mando de la tele.")
    };
    col()
        .key("en-la-tele")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(l.tk.bg[1])
        .px(24.0)
        .pb(90.0)
        .gap(12.0)
        .center()
        .child(if altavoz {
            icon(&icons::VOLUMEN, 48.0).color(l.tk.accent).inert()
        } else {
            tramado(
                s,
                l,
                &icons::grande::TELE,
                48.0,
                l.tk.tinta[0],
                (0.5, Agua::Marea),
                "tele",
            )
            .inert()
        })
        .child(
            text(donde_se_ve(v))
                .font(l.k.text(TextStyle::new(20.0, 600.0)))
                .color(l.tk.tinta[0])
                .align(Align::Center)
                .wrap()
                .max_w(520.0)
                .inert(),
        )
        .child(
            text(que)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .align(Align::Center)
                .wrap()
                .max_w(360.0)
                .inert(),
        )
        .children(subtitulos(l, v).map(|n| n.align(Align::Center).max_w(360.0).inert()))
        .child(
            Button::new(crate::idioma::dicho(if v.enviable() {
                t!("Seguir viéndolo aquí")
            } else {
                t!("Seguir oyéndolo aquí")
            }))
            .control_size(ControlSize::Large)
            .on_press(reproduccion::volver_de_la_tele)
            .build(&l.k)
            .key("volver-de-la-tele")
            .mt(8.0),
        )
}

/// Si manda a los Ajustes del Sistema, el botón que lleva allí.
fn del_mac(l: &Lienzo, dicho: &str) -> Option<El> {
    let rincon = crate::sistema::Rincon::del_que_habla(dicho)?;
    let boton = Button::new(t!("Abrir Ajustes del Sistema"))
        .control_size(ControlSize::Large)
        .on_press(move |s: &mut State| rincon.abrir(s));
    Some(boton.build(&l.k).key("ajustes-del-mac"))
}

/// La tele ha dejado de estar: qué ha pasado y por dónde seguir.
pub fn corte(l: &Lienzo, v: &Viendo) -> Option<El> {
    let c = v.corte.as_ref()?;
    let botones = if l.compacto { col() } else { row() };
    Some(
        col()
            .key("corte-tele")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .px(20.0)
            .pb(60.0)
            .center()
            .child(
                cristal(l, col().padding(20.0).gap(6.0).items_center().max_w(420.0))
                    .role("group")
                    .label(crate::idioma::dicho(c.que.clone()))
                    .live_region(rune::LiveRegion::Assertive)
                    .on_background_press(|_: &mut State| {})
                    .child(
                        text(c.que.clone())
                            .role("heading")
                            .font(l.k.ty.body_medium)
                            .color(l.tk.tinta[0])
                            .align(Align::Center)
                            .wrap_anywhere(),
                    )
                    .child(
                        text(c.detalle.clone())
                            .font(l.k.ty.ui)
                            .color(l.tk.tinta[1])
                            .align(Align::Center)
                            .wrap(),
                    )
                    .child(
                        botones
                            .pt(10.0)
                            .gap(8.0)
                            .items_center()
                            .child(lleno(
                                l,
                                "seguir-aqui",
                                t!("Seguir aquí"),
                                reproduccion::seguir_aqui,
                            ))
                            .child(
                                Button::new(t!("Volver a intentarlo"))
                                    .control_size(ControlSize::Large)
                                    .on_press(reproduccion::reintentar_tele)
                                    .build(&l.k)
                                    .key("reintentar-tele"),
                            )
                            .children(del_mac(l, &c.detalle)),
                    ),
            ),
    )
}
