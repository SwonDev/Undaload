//! «Esta noche»: el botón de un resultado, lo que hay apuntado y lo que se pregunta si no llega.

use crate::idioma::text;
use rune::{El, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant};
use undaload_sources::Category;

use super::Lienzo;
use super::ajustes::{Ajuste, Mando};
use super::descargas::{QUE_ES, ancho_de_que_es};
use super::dialogos::{Partes, cancelar, pie_de_varios};
use super::piezas::{dato, linea, principal, ver};
use super::portadas;
use crate::descarga::Que;
use crate::entregar;
use crate::estampas;
use crate::formato;
use crate::icons;
use crate::noche::{self, Cita, Duda, Marcha, Senalada};
use crate::obra;
use crate::state::{Resultado, State};
use crate::vista::piezas::Dice as _;
use crate::vista::tira;

/// ¿Sale en su ficha?
fn sale(s: &State, r: &Resultado) -> bool {
    noche::se_ofrece(r) && s.descarga_de(r).is_none() && !s.altas.contains_key(&r.clave())
}

/// El botón de la ficha, con lo que se puede prometer debajo. Con su nombre: una luna sola es el modo tranquilo.
pub(super) fn boton(s: &State, l: &Lienzo, r: &Resultado) -> Option<El> {
    if !sale(s, r) {
        return None;
    }
    let suya = r.clone();
    Some(
        col()
            .key("para-esta-noche")
            .w_full()
            .gap(6.0)
            .items_center()
            .child(
                Button::new(t!("Esta noche"))
                    .icon(&icons::NOCHE)
                    .control_size(ControlSize::Large)
                    .on_press(move |s: &mut State| noche::pedir(s, &suya, Senalada::Copia))
                    .build(&l.k)
                    .label(t!("Esta noche: descargarla y avisarme cuando se pueda ver"))
                    .key("esta-noche")
                    .w_full(),
            )
            .children(noche::promesa(s, r).map(|dicho| dato(l, dicho).max_lines(0))),
    )
}

/// El de una fila de resultados: vale cualquiera de las copias de su obra.
pub(super) fn en_la_fila(l: &Lienzo, r: &Resultado, titulo: &str, activa: bool) -> El {
    let suya = r.clone();
    IconButton::new(&icons::NOCHE)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Large)
        .dice_corto(
            t!("Dejar para esta noche"),
            tf!("Dejar para esta noche {titulo}"),
        )
        .on_press(move |s: &mut State| noche::pedir(s, &suya, Senalada::Obra))
        .build(&l.k)
        .focus_group_item(false)
        .tab_index(if activa { 0 } else { -1 })
}

/// Lo de esta noche, encima de la lista de Descargas.
pub(super) fn apartado(s: &State, l: &Lienzo) -> Option<El> {
    let citas = noche::a_la_vista(s);
    if citas.is_empty() {
        return None;
    }
    let ahora = crate::consultor::ahora();
    Some(
        col()
            .key("de-esta-noche")
            .w_full()
            .role("group")
            .label(t!("Esta noche"))
            .child(super::descargas::encabezado(
                l,
                t!("Esta noche"),
                l.tk.marea[1],
                citas.len().to_string(),
            ))
            .child(las_citas(s, l, &citas, ahora)),
    )
}

fn las_citas(s: &State, l: &Lienzo, citas: &[Cita], ahora: i64) -> El {
    col()
        .w_full()
        .role("list")
        .label(t!("Lo de esta noche"))
        .children(
            citas
                .iter()
                .enumerate()
                .map(|(i, c)| una(s, l, c, i, ahora)),
        )
}

fn una(s: &State, l: &Lienzo, c: &Cita, i: usize, ahora: i64) -> El {
    let m = noche::marcha(s, c, ahora);
    let (icono, tinta) = match &m {
        Marcha::Lista => (&icons::HECHO, l.tk.ok),
        Marcha::Tarde(_) | Marcha::ConCuidado => (&icons::RELOJ, l.tk.warn),
        Marcha::Parada(_) => (&icons::PARADA, l.tk.bad),
        Marcha::Llega(_) | Marcha::Esperando | Marcha::Comprobando => {
            (&icons::RELOJ, l.tk.tinta[1])
        }
    };
    let quitar = c.clave.clone();
    let verla = c.id.clone().filter(|_| m == Marcha::Lista).map(|id| {
        ver(t!("Ver"; "un vídeo"))
            .on_press(move |s: &mut State, tx: &mut Tx| entregar::hacer(s, &id, Que::Ver, tx))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "Ver {}, la de esta noche",
                c.titulo
            )))
            .key("ver-cita")
    });
    // Lo que no va a llegar así se arregla en su fila de Descargas, que tiene su botón.
    let ir =
        c.id.clone()
            .filter(|_| matches!(m, Marcha::Parada(_) | Marcha::ConCuidado))
            .map(|id| {
                Button::new(t!("Ver qué hacer"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| {
                        s.ir_a(crate::state::Pantalla::Descargas);
                        crate::runtime::mirar(s, Some(id.clone()));
                    })
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!("Ver qué hacer con {}", c.titulo)))
                    .key("arreglar-cita")
            });
    let fila = c.id.as_deref().and_then(|id| s.fila_por_id(id));
    let mini = [ancho_de_que_es(QUE_ES), QUE_ES];
    let dibujo = match &fila {
        Some(f) => super::vistazo::de_fila_de_descarga(s, l, f, mini),
        None => {
            let clase = if c.adulta {
                Category::Adult
            } else {
                obra::leer(&c.titulo, None).clase
            };
            let tema = portadas::Tema::de(estampas::obra(clase, &c.titulo), &c.clave);
            portadas::portada(s, l, tema, mini, l.tk.r_chip)
        }
    };
    row()
        .key(format!("cita-{}", c.clave))
        .role("listitem")
        .w_full()
        .min_h(l.k.text_size(52.0))
        .py(6.0)
        .gap(16.0)
        .items_center()
        .children((i > 0).then(|| el().absolute(0.0, 0.0).w_full().inert().child(linea(l))))
        .child(dibujo.a11y_hidden())
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(c.titulo.clone())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap_anywhere()
                        .max_lines(3)
                        .help_when_truncated(c.titulo.clone()),
                )
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .items_center()
                        .child(icon(icono, 14.0).color(tinta).a11y_hidden())
                        .child(
                            // Lleva la hora al final: si no cabe, sigue debajo, que cortada no dice nada.
                            dato(l, noche::frase(&m, c, ahora))
                                .max_lines(0)
                                .min_w(0.0)
                                .shrink(),
                        ),
                ),
        )
        .children(verla)
        .children(ir)
        .child(
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::GhostMuted)
                .dice(tf!(
                    "Quitar {} de esta noche. Se sigue descargando",
                    c.titulo
                ))
                .on_press(move |s: &mut State| noche::quitar(s, &quitar))
                .build(&l.k)
                .key("quitar-cita"),
        )
}

/// Con qué se distingue una copia de otra de la misma obra.
fn senas(r: &Resultado) -> String {
    let mut partes = obra::como_viene(r);
    partes.extend(r.hit.size.map(formato::tamano));
    if partes.is_empty() {
        return r.hit.title.clone();
    }
    partes.join(" · ")
}

pub(super) fn cuadro(l: &Lienzo, d: &Duda) -> Partes {
    let ahora = crate::consultor::ahora();
    let hora = noche::sobre_las(d.para, ahora);
    let parrafo = |dicho: String| text(dicho).font(l.k.ty.ui).color(l.tk.tinta[1]).wrap();
    let copia = |r: &Resultado, cuando: Option<i64>, bien: bool| {
        let dicho = cuando.map_or_else(
            || t!("No se sabe cuándo llegaría").to_owned(),
            |t| tf!("Lista sobre {}", noche::sobre_las(t, ahora)),
        );
        row()
            .w_full()
            .gap(12.0)
            .items_center()
            .padding(12.0)
            .radius(12.0)
            .fill(l.tk.fill[0])
            .border(1.0, l.tk.line[1])
            .child(
                icon(if bien { &icons::HECHO } else { &icons::RELOJ }, 18.0)
                    .color(if bien { l.tk.ok } else { l.tk.warn })
                    .a11y_hidden(),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(senas(r))
                            .font(l.k.ty.ui_medium)
                            .color(l.tk.tinta[0])
                            .wrap(),
                    )
                    .child(dato(l, dicho)),
            )
    };
    let titulo = obra::de_resultado(&d.pedida);
    let cuerpo = if d.llega {
        let tarde = d.cuando_la_pedida.map_or_else(
            || {
                tf!(
                    "«{titulo}» ({}) no llega a {hora}. Esta sí:",
                    senas(&d.pedida)
                )
            },
            |t| {
                tf!(
                    "«{titulo}» ({}) estaría sobre {}. Esta sí llega:",
                    senas(&d.pedida),
                    noche::sobre_las(t, ahora)
                )
            },
        );
        col()
            .w_full()
            .gap(12.0)
            .child(parrafo(tarde))
            .child(copia(&d.propuesta, d.cuando, true))
    } else {
        col()
            .w_full()
            .gap(12.0)
            .child(parrafo(tf!(
                "Con tu conexión, ninguna copia de «{titulo}» está a {hora}. La que antes llega:"
            )))
            .child(copia(&d.propuesta, d.cuando, false))
    };
    let la_mia = d.llega.then(|| {
        Button::new(t!("La mía, aunque tarde"))
            .on_press(|s: &mut State| noche::responder(s, true))
            .build(&l.k)
            .key("noche-la-pedida")
    });
    let nombre = if d.llega {
        t!("Descargar la que llega")
    } else {
        t!("Descargarla y avisarme")
    };
    let aceptar = Button::new(crate::idioma::dicho(nombre))
        .skin(principal(&l.k, &l.tk))
        .on_press(|s: &mut State| noche::responder(s, false))
        .build(&l.k)
        .key("noche-aceptar");
    let otros = [Some(cancelar(l)), la_mia].into_iter().flatten().collect();
    let pie = pie_de_varios(l, otros, aceptar);
    (t!("No llega a tiempo"), "", cuerpo, pie)
}

/// A qué hora se quiere tener listo lo de «Esta noche».
pub(super) fn hora_en_ajustes(s: &State, l: &Lienzo) -> Ajuste {
    let nombres = noche::HORAS.map(|h| format!("{h}:00"));
    let nombres: Vec<&str> = nombres.iter().map(String::as_str).collect();
    let puesta = noche::HORAS
        .iter()
        .position(|h| *h == s.preferencias.noche.hora);
    super::ajustes::fila(
        l,
        t!("«Esta noche», a las"),
        t!("Lo que dejes para esta noche se elige para que llegue a esa hora"),
        Mando::ancho(
            tira::elegir(
                l,
                t!("A qué hora es «Esta noche»"),
                &nombres,
                None,
                puesta,
                super::ajustes::para_el_mando(l),
                |s, i, _| noche::cambiar_hora(s, noche::HORAS[i]),
            )
            .key("hora-de-esta-noche"),
        ),
    )
}
