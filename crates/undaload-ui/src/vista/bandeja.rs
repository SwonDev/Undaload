//! El panel que sale del icono de la barra de menús: lo que baja, lo que ha terminado y lo que suena, con sus
//! mandos, y un hueco para añadir. Y la señal de la primera vez, que dice dónde se ha quedado Undaload.

use crate::idioma::text;
use rune::{
    Color, Cx, El, LiveRegion, ScrollSpec, SystemMaterial, TextStyle, Tx, col, el, icon, row,
};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, TextInput};

use super::descargas::{
    ancho_de_que_es, barra, color, color_del_fallo, que_es, que_se_anade, situacion_hasta,
};
use super::marea::cresta;
use super::musica::{caratula, paso, pausa};
use super::piezas::{dato, estado, estado_corto, linea, peligro, principal, ver};
use super::{Lienzo, canto, olita};
use crate::al_acabar::AlAcabar;
use crate::bandeja::Quitar;
use crate::bandeja::panel::{self, Cual};
use crate::descarga::{self, Que};
use crate::entregar;
use crate::formato;
use crate::icons;
use crate::marcha::Marcha;
use crate::runtime::{self, Orden};
use crate::state::{Alta, Fila, Pantalla, State, Tono};
use crate::vista::piezas::Dice as _;
use crate::vista::tira::{self, Cabida};

/// Aire con los bordes.
const AIRE: f32 = 14.0;
/// Lo que mide la cabecera.
const CABECERA: f32 = 84.0;
/// Lo alta que puede ser la lista; lo demás se desplaza.
const LISTA: f32 = 316.0;
/// Las que se enseñan aquí: el resto, en la ventana.
const FILAS: usize = 60;
/// Alto de la miniatura de cada una: el de las filas de Descargas, que con menos no se lee.
const DIBUJO: f32 = 40.0;
/// Entre el dibujo, lo que se lee y los botones de una fila.
const ENTRE: f32 = 10.0;
/// Lo que ocupa cada botón de icono, con holgura.
const BOTON: f32 = 24.0;
/// Alto del agua de la cabecera, que asoma por debajo de lo que se lee.
const AGUA: f32 = 46.0;
/// Lo que se sube para que la cresta caiga dentro.
const SUBE: f32 = 16.0;

pub fn panel_de_la_barra(s: &State, cx: &mut Cx<State>) -> El {
    let l = Lienzo::aparte(s, cx);
    let Some(p) = &s.bandeja.panel else {
        return el().w_full();
    };
    // El que se está cerrando no enseña lo del nuevo.
    if cx.window_key() != Some(p.clave()) {
        return el().w_full();
    }
    cx.web_focus();
    super::piezas::foco_y_ayudas(cx, &l.k, &l.tk);
    s.bandeja
        .agua
        .quieto
        .set(s.apariencia.efectos.reduce(cx.is_reduced_motion()));
    match p.cual {
        Cual::Gestor => hoja(&l, gestor(s, &l))
            .role("dialog")
            .label(t!("Undaload"))
            .on_paste(|s: &mut State, texto: &str, tx: &mut Tx| panel::anadir(s, texto, tx)),
        Cual::Senal { se_ve } => senal(&l, se_ve, p.punta),
    }
}

/// El mismo vidrio que la ventana, de una pieza.
fn hoja(l: &Lienzo, dentro: El) -> El {
    let capa = || el().absolute(0.0, 0.0).w_full().h_full().inert();
    col()
        .key("panel-de-la-barra")
        .w_full()
        .system_material_with(SystemMaterial::Backdrop, l.tk.trasluz())
        .children(super::escritorio::detras(l, 0.0))
        .child(capa().fill(l.tk.pagina()))
        .child(capa().gradient(
            l.tk.brillo(),
            Color {
                a: 0.0,
                ..Color::WHITE
            },
        ))
        .child(dentro)
        .children(
            l.tk.translucido()
                .then(|| canto(l, "canto-panel-barra", 1.0)),
        )
}

/// Un botón de icono de los de aquí.
fn boton(icono: &'static rune::Icon, nombre: impl Into<String>) -> IconButton {
    IconButton::new(icono)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .dice(nombre.into())
}

/// Lo que hay que ver en la ventana: se abre, se va el panel y se hace.
fn en_la_ventana(s: &mut State, tx: &mut Tx, hacer: impl FnOnce(&mut State, &mut Tx)) {
    s.bandeja.cerrar_panel();
    crate::sistema::abrir_ventana();
    hacer(s, tx);
}

fn gestor(s: &State, l: &Lienzo) -> El {
    let filas = s.filas_hechas();
    let m = Marcha::con(s, &filas);
    let vivas: Vec<&Fila> = filas.iter().filter(|f| !f.terminada()).collect();
    let altas: Vec<(&String, &Alta)> = s.altas.iter().collect();
    let terminadas: Vec<Fila> = s
        .bandeja
        .terminadas
        .iter()
        .filter_map(|id| s.fila_por_id(id))
        .filter(Fila::terminada)
        .collect();
    let nada = vivas.is_empty() && altas.is_empty() && terminadas.is_empty();
    col()
        .w_full()
        .child(cabecera(s, l, m))
        .child(if nada {
            sin_nada(l, m)
        } else {
            lista(s, l, &vivas, &altas, &terminadas)
        })
        .children(
            (vivas.len() + altas.len() > 1)
                .then(|| col().w_full().child(linea(l)).child(a_todas(s, l, &filas))),
        )
        .children(s.musica.hay().then(|| suena(s, l)).flatten())
        .child(linea(l))
        .child(hueco(s, l))
        .children(aviso(s, l))
        .child(linea(l))
        .children(
            (m.por_acabar() || s.bandeja.al_acabar != AlAcabar::Nada).then(|| al_acabar(s, l)),
        )
        .child(pie(s, l))
}

fn cabecera(s: &State, l: &Lienzo, m: Marcha) -> El {
    let velocidad = s.velocidad();
    let titulo = match m.bajan {
        _ if s.sin_red => t!("Sin conexión").to_owned(),
        0 if m.se_comprueban > 0 => t!("Comprobando").to_owned(),
        0 if m.se_analizan > 0 => t!("Buscando virus").to_owned(),
        0 if m.se_comparten > 0 => tf!("Compartiendo {}", m.se_comparten),
        0 => t!("Undaload").to_owned(),
        1 => t!("Descargando 1").to_owned(),
        n => tf!("Descargando {n}"),
    };
    let tranquilo = s.tranquilo;
    col()
        .w_full()
        .h(l.k.text_size(CABECERA))
        .child(
            el().absolute(0.0, l.k.text_size(CABECERA) - AGUA)
                .w_full()
                .h(AGUA)
                .inert()
                .clip_rounded(0.0)
                .mask_fade_x(0.1, 0.1)
                // Se deshace en la lista: cortada a media ola, quedaría en motas sueltas.
                .child(
                    el().w_full().h_full().mask_fade_y(0.0, 0.5).child(
                        // Un poco más arriba: se ve la ola entera, y no solo sus puntas.
                        el().absolute(0.0, -SUBE)
                            .w_full()
                            .h(AGUA + SUBE)
                            .child(cresta(l, &s.bandeja.agua, l.ancho, AGUA + SUBE)),
                    ),
                ),
        )
        .child(
            row()
                .w_full()
                .px(AIRE)
                .pt(10.0)
                .gap(8.0)
                .items_center()
                .child(
                    text(titulo)
                        .role("heading")
                        .font(l.k.text(TextStyle::new(15.0, 600.0)))
                        .color(l.tk.tinta[0])
                        .truncate()
                        .grow(1.0),
                )
                .children((velocidad > 0).then(|| {
                    text(formato::velocidad(velocidad))
                        .font(l.k.text(TextStyle::new(15.0, 450.0)))
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.accent)
                }))
                .child(
                    boton(
                        if tranquilo {
                            &icons::lleno::TRANQUILO
                        } else {
                            &icons::TRANQUILO
                        },
                        t!("Modo tranquilo"),
                    )
                    .pressed(tranquilo)
                    .on_press(runtime::alternar_tranquilo)
                    .build(&l.k)
                    .key("tranquilo-barra"),
                ),
        )
}

fn sin_nada(l: &Lienzo, m: Marcha) -> El {
    let dice = if m.se_comparten > 0 {
        t!("No se está descargando nada. Lo que compartes sigue disponible para otros.")
    } else {
        t!("No se está descargando nada. Pega un enlace aquí debajo o abre Undaload para buscar.")
    };
    col().w_full().px(AIRE).pt(6.0).pb(16.0).child(
        text(dice)
            .font(l.k.ty.ui)
            .color(l.tk.tinta[1])
            .wrap()
            .w_full(),
    )
}

fn lista(
    s: &State,
    l: &Lienzo,
    vivas: &[&Fila],
    altas: &[(&String, &Alta)],
    terminadas: &[Fila],
) -> El {
    let mas = vivas.len().saturating_sub(FILAS);
    let dentro = col()
        .role("list")
        .label(t!("Descargas"))
        .w_full()
        .px(AIRE - 6.0)
        .pb(6.0)
        .children(altas.iter().map(|(clave, a)| anadiendose(s, l, clave, a)))
        .children(vivas.iter().take(FILAS).map(|f| en_curso(s, l, f)))
        .children((mas > 0).then(|| {
            Button::new(crate::idioma::dicho(tf!("Ver las otras {mas}")))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    en_la_ventana(s, tx, |s, _| s.ir_a(Pantalla::Descargas));
                })
                .build(&l.k)
                .key("ver-las-otras")
        }))
        .children((!terminadas.is_empty()).then(|| {
            text(t!("Terminado"))
                .role("heading")
                .font(l.k.ty.text_small_medium)
                .color(l.tk.tinta[1])
                .px(6.0)
                .pt(if vivas.is_empty() { 2.0 } else { 10.0 })
                .pb(2.0)
        }))
        .children(terminadas.iter().map(|f| terminada(s, l, f)));
    el().key("lista-barra")
        .w_full()
        .max_h(LISTA)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(28.0)
        .child(dentro)
}

/// Una que su motor aún no conoce: puede que nadie la comparta, así que también se puede dejar.
fn anadiendose(s: &State, l: &Lienzo, clave: &str, a: &Alta) -> El {
    let titulo = crate::candado::titulo_del_alta(s, clave, a);
    let (que, dice) = match &a.fallo {
        Some(fallo) => (
            if a.sigue {
                t!("Cancelar")
            } else {
                t!("Descartar")
            },
            // Entero: aquí no hay otro sitio donde leerlo.
            col()
                .min_w(0.0)
                .gap(2.0)
                .child(estado(
                    l,
                    &icons::ALERTA,
                    crate::altas::por_que_no_entra(a, false).unwrap_or_else(|| fallo.clone()),
                    color_del_fallo(l, a),
                ))
                .children(a.sigue.then(|| dato(l, crate::altas::como_va(a)))),
        ),
        None => (t!("Cancelar"), dato(l, crate::altas::como_va(a))),
    };
    let suya = clave.to_owned();
    row()
        .key(format!("alta-barra-{clave}"))
        .role("listitem")
        .w_full()
        .px(6.0)
        .py(7.0)
        .gap(10.0)
        .items_center()
        // Vacío: aún no hay nada bajado. Así empieza donde las demás.
        .child(que_se_anade(s, l, clave, a, DIBUJO))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(nombre(l, titulo.clone()))
                .child(dice),
        )
        .children(a.fallo.is_none().then(|| olita(l)))
        .child(
            boton(&icons::QUITAR, format!("{que} {titulo}"))
                .on_press(move |s: &mut State| runtime::cancelar_alta(s, &suya))
                .build(&l.k)
                .key(format!("cancelar-barra-{clave}")),
        )
}

fn nombre(l: &Lienzo, titulo: String) -> El {
    text(titulo)
        .font(l.k.ty.ui_medium)
        .color(l.tk.tinta[0])
        .truncate()
        .min_w(0.0)
}

fn fila(l: &Lienzo, clave: String, titulo: String) -> El {
    row()
        .key(clave)
        .role("listitem")
        .label(crate::idioma::dicho(titulo))
        .w_full()
        .px(6.0)
        .py(7.0)
        .gap(ENTRE)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[0])
}

fn en_curso(s: &State, l: &Lienzo, f: &Fila) -> El {
    let se_ve = crate::candado::deja_ver_la_fila(s, f);
    let titulo = crate::candado::titulo(s, f);
    if s.bandeja.por_quitar == Some(Quitar::Una(f.id.clone())) {
        let borra = matches!(
            entregar::quitar(s, f),
            crate::state::Dialogo::Quitar { borra: true, .. }
        );
        return confirmar(
            l,
            tf!("¿Quitar «{titulo}»?"),
            if borra {
                t!("Se borra lo que lleva descargado")
            } else {
                t!("Lo descargado se queda en su carpeta")
            },
            if borra {
                t!("Quitar y borrar")
            } else {
                t!("Quitar")
            },
        )
        .key(format!("quitar-barra-{}", f.id));
    }
    let hace = |que: Que| {
        let id = f.id.clone();
        move |s: &mut State, tx: &mut Tx| entregar::hacer(s, &id, que, tx)
    };
    let marcha = descarga::marcha(s, f).map(|(que, orden)| {
        boton(
            if orden == Orden::Pausar {
                &icons::PAUSAR
            } else {
                &icons::SEGUIR
            },
            format!("{que} {titulo}"),
        )
        .on_press(hace(Que::Marcha))
        .build(&l.k)
        .key(format!("marcha-barra-{}", f.id))
    });
    let id = f.id.clone();
    let botones = if marcha.is_some() { 2.0 } else { 1.0 };
    let dibujo = if se_ve {
        ancho_de_que_es(DIBUJO) + ENTRE
    } else {
        0.0
    };
    let cabe = l.ancho - 2.0 * AIRE - dibujo - ENTRE - botones * l.k.text_size(BOTON);
    fila(l, format!("barra-{}", f.id), titulo.clone())
        // Tapada, tampoco su imagen.
        .children(se_ve.then(|| que_es(s, l, f, DIBUJO)))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(nombre(l, titulo.clone()))
                .children(descarga::con_avance(s, f).then(|| barra(l, f)))
                .child(situacion_hasta(s, l, f, cabe)),
        )
        .child(
            row().instant_changes().children(marcha).child(
                boton(&icons::QUITAR, tf!("Quitar {titulo}"))
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        s.bandeja.por_quitar = Some(Quitar::Una(id.clone()));
                        tx.focus_when_shown("no-quitar", false);
                    })
                    .build(&l.k)
                    .key(format!("quitar-barra-boton-{}", f.id)),
            ),
        )
}

/// La pregunta, en el sitio de lo que se va a quitar.
/// Lo que dice el botón rojo es lo que hace: de eD2k, además de quitarla, se borra lo bajado.
fn confirmar(l: &Lienzo, pregunta: String, nota: &'static str, si: &'static str) -> El {
    row()
        .role("group")
        .label(crate::idioma::dicho(pregunta.clone()))
        .w_full()
        .px(6.0)
        .py(8.0)
        .gap(10.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .fill(l.tk.fill[1])
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(nombre(l, pregunta))
                // Dice qué pasa con lo descargado: entero, aunque ocupe dos renglones.
                .child(dato(l, nota).max_lines(0)),
        )
        .child(
            Button::new(t!("No"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| s.bandeja.por_quitar = None)
                .build(&l.k)
                .key("no-quitar"),
        )
        .child(
            Button::new(crate::idioma::dicho(si))
                .skin(peligro(&l.k))
                .on_press(panel::quitar)
                .build(&l.k)
                .key("si-quitar"),
        )
}

fn terminada(s: &State, l: &Lienzo, f: &Fila) -> El {
    let se_ve = crate::candado::deja_ver_la_fila(s, f);
    let titulo = crate::candado::titulo(s, f);
    let opciones = descarga::opciones(s, f);
    let (icono, tinte, dice) = descarga::en_breve(s, f);
    let con_palabra = |que: Que| {
        let o = descarga::ofrece(&opciones, que)?;
        let id = f.id.clone();
        Some(
            ver(if que == Que::Abrir {
                t!("Abrir").to_owned()
            } else {
                o.nombre.trim_end_matches('…').to_owned()
            })
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if que == Que::Abrir {
                    entregar::hacer(s, &id, que, tx);
                    s.bandeja.cerrar_panel();
                } else {
                    en_la_ventana(s, tx, |s, tx| entregar::hacer(s, &id, que, tx));
                }
            })
            .build(&l.k)
            .label(crate::idioma::dicho(format!(
                "{} {titulo}",
                o.nombre.trim_end_matches('…')
            )))
            .key(format!("{}-barra-{}", que.clave(), f.id)),
        )
    };
    fila(l, format!("barra-{}", f.id), titulo.clone())
        // Tapada, tampoco su imagen.
        .children(se_ve.then(|| que_es(s, l, f, DIBUJO)))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(nombre(l, titulo.clone()))
                .child(estado_corto(l, icono, dice, color(l, tinte))),
        )
        // Uno solo: lo que se ve aquí no necesita otro que lo abra con otra app.
        .children(
            con_palabra(Que::Ver)
                .or_else(|| con_palabra(Que::Abrir))
                .filter(|_| se_ve),
        )
}

/// Lo mismo a todas a la vez.
fn a_todas(s: &State, l: &Lienzo, filas: &[Fila]) -> El {
    if s.bandeja.por_quitar == Some(Quitar::Todas) {
        let cuantas = s.altas.len() + filas.iter().filter(|f| !f.terminada()).count();
        let borra = filas.iter().filter(|f| !f.terminada()).any(|f| {
            matches!(
                entregar::quitar(s, f),
                crate::state::Dialogo::Quitar { borra: true, .. }
            )
        });
        let (nota, si) = if borra {
            (
                t!("De las de eD2k se borra lo descargado"),
                t!("Quitar y borrar"),
            )
        } else {
            (t!("Lo terminado se queda como está"), t!("Quitar"))
        };
        return el().w_full().px(AIRE - 6.0).py(8.0).child(confirmar(
            l,
            tf!("¿Quitar las {cuantas}?"),
            nota,
            si,
        ));
    }
    let una = |nombre: &'static str, clave: &'static str, puede: bool, hacer: fn(&mut State)| {
        Button::new(crate::idioma::dicho(nombre))
            .control_size(ControlSize::Small)
            .disabled(!puede)
            .on_press(hacer)
            .build(&l.k)
            .key(clave)
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0)
    };
    // Fuera de lo que se desplaza: la raya dice dónde acaba la lista.
    row()
        .w_full()
        .px(AIRE)
        .py(8.0)
        .gap(6.0)
        .child(una(
            t!("Pausar todas"),
            "pausar-todas-barra",
            filas
                .iter()
                .any(|f| f.viva && descarga::se_puede_pausar(s, f)),
            runtime::pausar_todo,
        ))
        .child(una(
            t!("Continuar todas"),
            "seguir-todas-barra",
            filas
                .iter()
                .any(|f| f.viva && descarga::se_puede_seguir(s, f)),
            runtime::seguir_todo,
        ))
        .child(una(t!("Quitar todas"), "quitar-todas-barra", true, |s| {
            s.bandeja.por_quitar = Some(Quitar::Todas);
        }))
}

fn suena(s: &State, l: &Lienzo) -> Option<El> {
    let t = s.musica.cola.actual()?;
    Some(
        col().w_full().child(linea(l)).child(
            row()
                .key("suena-barra")
                .role("group")
                .label(crate::idioma::dicho(tf!("Suena: {}", t.titulo)))
                .w_full()
                .px(AIRE)
                .py(8.0)
                .gap(10.0)
                .items_center()
                .child(caratula(s, l, Some(&t.pieza.ruta), &t.titulo, 36.0, 6.0))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(nombre(l, t.titulo.clone()))
                        .children(
                            (!t.artista.is_empty()).then(|| dato(l, t.artista.clone()).truncate()),
                        ),
                )
                .child(
                    row()
                        .items_center()
                        .child(paso(l, false, false))
                        .child(pausa(s, l, 30.0))
                        .child(paso(l, true, false)),
                ),
        ),
    )
}

fn enlace_escrito(s: &State) -> bool {
    !s.bandeja.enlace.text.trim().is_empty()
}

/// Pegar o soltar algo.
fn hueco(s: &State, l: &Lienzo) -> El {
    let caja = row()
        .key("hueco-barra")
        .w_full()
        .px(AIRE)
        .py(10.0)
        .gap(8.0)
        .items_center()
        .on_drop_files(|s: &mut State, rutas, tx: &mut Tx| panel::recibir(s, rutas, tx))
        .on_drop_text(|s: &mut State, texto, tx: &mut Tx| panel::anadir(s, texto, tx))
        .on_drop_hover(|s: &mut State, dentro, _: &mut Tx| s.bandeja.encima = dentro)
        .child(
            TextInput::new(&s.bandeja.enlace)
                .label(t!("Enlace para descargar"))
                .placeholder(super::piezas::ayuda(t!(
                    "Pega o suelta un enlace o un archivo"
                )))
                .width(None)
                .on_edit(|s: &mut State| &mut s.bandeja.enlace)
                .on_submit(|s: &mut State, tx: &mut Tx| panel::anadir_escrito(s, tx))
                .build(&l.k)
                .key("enlace-barra")
                .min_w(0.0)
                .grow(1.0),
        )
        .children(enlace_escrito(s).then(|| {
            Button::new(t!("Descargar"))
                .skin(principal(&l.k, &l.tk))
                .on_press(panel::anadir_escrito)
                .build(&l.k)
                .key("bajar-barra")
        }));
    if s.bandeja.encima {
        caja.fill(l.tk.accent.alpha(0.16))
    } else {
        caja
    }
}

/// Lo último que ha pasado, que con la ventana cerrada solo se puede leer aquí.
fn aviso(s: &State, l: &Lienzo) -> Option<El> {
    let a = s.aviso_a_la_vista()?;
    let (icono, color) = match a.tono {
        Tono::Bien => (&icons::HECHO, l.tk.ok),
        Tono::Ojo => (&icons::ALERTA, l.tk.warn),
        Tono::Mal(_) => (&icons::ALERTA, l.tk.bad),
    };
    Some(
        el().key("aviso-barra")
            .role("status")
            .live_region(LiveRegion::Polite)
            .w_full()
            .px(AIRE)
            .pb(10.0)
            .child(estado(l, icono, a.texto.clone(), color)),
    )
}

/// Qué hace el Mac cuando no quede nada. Vale para esta vez.
fn al_acabar(s: &State, l: &Lienzo) -> El {
    textos! { const NOMBRE: &str = t!("Al acabar"); }
    let nombres = AlAcabar::TODOS.map(AlAcabar::nombre);
    let puesto = AlAcabar::TODOS
        .iter()
        .position(|q| *q == s.bandeja.al_acabar);
    col()
        .w_full()
        .px(AIRE)
        .pt(10.0)
        .gap(6.0)
        .child(text(*NOMBRE).font(l.k.ty.ui).color(l.tk.tinta[1]))
        .child(
            tira::elegir(
                l,
                *NOMBRE,
                &nombres,
                None,
                puesto,
                Cabida::Todo(l.ancho - 2.0 * AIRE),
                |s, i, _| crate::al_acabar::elegir(s, AlAcabar::TODOS[i]),
            )
            .key("al-acabar"),
        )
}

fn pie(s: &State, l: &Lienzo) -> El {
    let abrir = Button::new(t!("Abrir Undaload"));
    // Con un enlace escrito, lo principal es bajarlo.
    let abrir = if enlace_escrito(s) {
        abrir
    } else {
        abrir.skin(principal(&l.k, &l.tk))
    };
    row()
        .w_full()
        .px(AIRE)
        .py(10.0)
        .gap(6.0)
        .items_center()
        .child(
            abrir
                .on_press(|s: &mut State, tx: &mut Tx| en_la_ventana(s, tx, |_, _| {}))
                .build(&l.k)
                .key("abrir-undaload"),
        )
        .child(
            Button::new(t!("Ajustes"))
                .on_press(|s: &mut State, tx: &mut Tx| {
                    en_la_ventana(s, tx, |s, _| s.ir_a(Pantalla::Ajustes));
                })
                .build(&l.k)
                .key("ajustes-barra"),
        )
        .child(el().grow(1.0))
        .child(
            Button::new(t!("Salir del todo"))
                .on_press(|_: &mut State, tx: &mut Tx| tx.quit())
                .build(&l.k)
                .key("salir-del-todo-barra"),
        )
}

/// La señal de la primera vez: una línea, con la ola que la une al icono.
fn senal(l: &Lienzo, se_ve: bool, punta: f32) -> El {
    let (titulo, dice) = if se_ve {
        (
            t!("Sigo aquí arriba"),
            t!("Las descargas no se paran. Púlsame para ver cómo van o para salir del todo."),
        )
    } else {
        (
            t!("Sigo en marcha, en el Dock"),
            t!(
                "No se me ve en la barra de menús. Para hacerme sitio, quita algún icono o mira Ajustes del \
             Sistema › Barra de menús."
            ),
        )
    };
    let dentro = row()
        .w_full()
        .px(AIRE)
        .pt(if se_ve { 16.0 } else { 12.0 })
        .pb(12.0)
        .gap(12.0)
        .items_center()
        .child(icon(&icons::MARCA, 30.0).color(l.tk.accent))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(titulo)
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap(),
                )
                .child(
                    text(dice)
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[1])
                        .wrap(),
                ),
        );
    hoja(l, dentro)
        .role("button")
        .label(crate::idioma::dicho(format!("{titulo}. {dice}")))
        .live_region(LiveRegion::Polite)
        .on_press(panel::abrir_gestor)
        .children(se_ve.then(|| {
            icon(&icons::PUNTA_ARRIBA, 14.0)
                .color(l.tk.accent)
                .absolute(punta - 7.0, 1.0)
                .inert()
                .a11y_hidden()
        }))
}
