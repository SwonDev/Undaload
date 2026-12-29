//! Una fuente que propone el asistente: qué es, qué ha dado al probarla y su botón. Una tarjeta por fuente.

use crate::idioma::text;
use rune::{El, Tx, col, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize};
use undaload_sources::source::SourceKind;

use super::Lienzo;
use super::fuentes::icono_de;
use super::marea::olita;
use super::piezas::{dato, estado, letra_grande, principal};
use crate::formato;
use crate::fuente_nueva::{self as nueva, MUESTRA, Paso, Propuesta, Propuestas};
use crate::icons;
use crate::state::State;
use crate::webs::Hallazgo;

/// Lo que ocupa su dibujo con el hueco: lo de debajo empieza donde su nombre.
const SANGRIA: f32 = 28.0;

pub(super) fn tarjetas(s: &State, l: &Lienzo, i: usize, p: &Propuestas) -> El {
    // Un solo botón lleno: el de la primera que se puede añadir. Con una ficha al lado, el lleno es el de ella.
    let falta = |f: &Propuesta| {
        matches!(
            f.paso,
            Paso::Entrar(_)
                | Paso::Usuario(_)
                | Paso::EsPersona(_)
                | Paso::EnSuWeb { .. }
                | Paso::SeMuda(_)
        ) || f.probada().is_some() && f.la_tiene(s).is_none()
    };
    let primera = p.fuentes.iter().position(falta);
    let primera = primera.filter(|_| s.ficha().is_none());
    let fuentes = p.fuentes.iter().enumerate();
    if let Some((hay, van)) = p.buscando {
        return buscando(l, i, hay, van);
    }
    col()
        .key(format!("fuentes-{i}"))
        .role("list")
        .label(t!("Fuentes que te propongo"))
        .w_full()
        .gap(10.0)
        .children(fuentes.map(|(n, f)| tarjeta(s, l, p.id, n, f, primera == Some(n))))
}

/// Mientras se buscan: por dónde va, y que se prueban aparte.
fn buscando(l: &Lienzo, i: usize, hay: usize, van: usize) -> El {
    let va = match (hay, van) {
        (0, _) => t!("Miro dónde puede estar").to_owned(),
        (1, _) => t!("He encontrado una. Hago una búsqueda en ella").to_owned(),
        _ => tf!("He encontrado {hay}. Hago una búsqueda en cada una: van {van}"),
    };
    col()
        .key(format!("fuentes-{i}"))
        .w_full()
        .gap(8.0)
        .child(
            row()
                .role("status")
                .live_region(rune::LiveRegion::Polite)
                .gap(10.0)
                .items_center()
                .child(olita(l))
                .child(dato(l, va).wrap().max_lines(2).min_w(0.0).shrink()),
        )
        .child(
            dato(
                l,
                t!("Las pruebo aparte, sin tus cuentas. No se busca en ninguna hasta que la añadas."),
            )
            .wrap()
            .max_lines(0)
            .pl(SANGRIA),
        )
}

fn tarjeta(s: &State, l: &Lienzo, id: u64, n: usize, f: &Propuesta, llena: bool) -> El {
    let nombre = formato::de_fuera(&f.nombre).into_owned();
    let datos = [f.sitio.as_str(), f.que_tiene.as_str()];
    // La que no dice cómo se llama lleva su dirección de nombre: no se repite.
    let datos = datos
        .into_iter()
        .filter(|t| !t.is_empty() && *t != f.nombre);
    let datos = datos.collect::<Vec<_>>().join(" · ");
    let quien = row()
        .gap(10.0)
        .items_start()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .child(icon(icono_de(SourceKind::Propio), 18.0).color(l.tk.tinta[1]))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(nombre.clone())
                        .role("heading")
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap()
                        .max_lines(2),
                )
                .children((!datos.is_empty()).then(|| dato(l, datos).wrap().max_lines(2))),
        );
    let cuerpo = match &f.paso {
        Paso::Probando => Some(
            row()
                .role("status")
                .live_region(rune::LiveRegion::Polite)
                .gap(10.0)
                .items_center()
                .child(olita(l))
                .child(dato(l, t!("Hago una búsqueda en ella para ver qué da"))),
        ),
        // Lo que está tapado no se lee tampoco aquí.
        Paso::Probada(h) if h.es_adulta() && crate::candado::tapado(s) => Some(
            dato(l, tapada(s)).wrap().max_lines(0),
        ),
        Paso::Probada(h) => Some(muestra(l, h)),
        Paso::Entrar(_) => Some(
            dato(
                l,
                t!("Pide una cuenta. Se entra en su web, dentro de Undaload: tu contraseña no pasa por esta conversación."),
            )
            .wrap()
            .max_lines(0),
        ),
        Paso::Usuario(_) => Some(
            dato(
                l,
                t!("Pide usuario y contraseña. Se escriben en su cuadro: no pasan por esta conversación."),
            )
            .wrap()
            .max_lines(0),
        ),
        Paso::EsPersona(_) => Some(
            dato(
                l,
                t!("Quiere comprobar que eres una persona. Eso lo haces tú en su web, dentro de Undaload, y después se prueba otra vez."),
            )
            .wrap()
            .max_lines(0),
        ),
        Paso::Seguir(_) => Some(
            dato(
                l,
                t!("Esta web no deja buscar: solo enseña lo último que publica. La puedes seguir y te digo lo que vaya saliendo."),
            )
            .wrap()
            .max_lines(0),
        ),
        Paso::EnSuWeb { motivo, .. } => Some(
            dato(
                l,
                tf!("{motivo}. Puedes buscar tú en ella, dentro de Undaload."),
            )
            .wrap()
            .max_lines(0),
        ),
        Paso::SeMuda(nueva) => Some(
            dato(l, {
                let suyo = crate::webs::servidor(&f.prueba.0);
                crate::webs::se_muda(suyo.as_deref().unwrap_or(&f.sitio), nueva)
            })
                .wrap()
                .max_lines(0),
        ),
        Paso::DeSerie(_) => None,
        Paso::MasTarde { motivo, .. } => {
            let motivo = formato::mayuscula(motivo);
            Some(
                dato(l, tf!("{motivo}. Lo vuelvo a probar luego y te aviso."))
                    .wrap()
                    .max_lines(0),
            )
        }
        Paso::Fallo(motivo) => Some(estado(
            l,
            &icons::ALERTA,
            formato::mayuscula(motivo),
            l.tk.bad,
        )),
    };
    let debajo = l.compacto || letra_grande(l);
    let mando = mando(s, l, (id, n), f, &nombre, llena);
    let caja = col()
        .key(format!("fuente-{id}-{n}"))
        .role("listitem")
        .w_full()
        .px(12.0)
        .py(12.0)
        .gap(10.0)
        .radius(l.tk.r_card)
        .fill(l.tk.fill[0])
        .border(1.0, l.tk.line[0]);
    let (al_lado, abajo) = if debajo { (None, mando) } else { (mando, None) };
    caja.child(
        row()
            .w_full()
            .gap(14.0)
            .items_start()
            .child(quien)
            .children(al_lado),
    )
    .children(cuerpo.map(|c| c.pl(SANGRIA)))
    .children(abajo.map(|m| row().w_full().justify_end().child(m)))
}

/// Es para adultos, y ahora eso no se enseña.
fn tapada(s: &State) -> &'static str {
    if crate::adultos::apagado(s) {
        t!(
            "Es una web para adultos, y ahora tienes puesto que lo de adultos no se vea. Cámbialo en Ajustes, en «Contenido para adultos», y la añado."
        )
    } else {
        t!("Es una web para adultos. Ábrela con Touch ID para ver qué ha dado.")
    }
}

/// Lo que ha dado de verdad: cuánto, los primeros y qué se baja de cada uno.
fn muestra(l: &Lienzo, h: &Hallazgo) -> El {
    let cuantos = match h.cuantos {
        1 => t!("Ha dado 1 resultado").to_owned(),
        n => tf!("Ha dado {n} resultados"),
    };
    let titulos = h.muestra.iter().take(MUESTRA).enumerate();
    col()
        .w_full()
        .gap(6.0)
        .child(dato(l, cuantos))
        .children(titulos.map(|(i, (titulo, que))| {
            let titulo = formato::de_fuera(titulo).into_owned();
            row()
                .key(format!("muestra-{i}"))
                .w_full()
                .gap(12.0)
                .items_center()
                .child(
                    text(titulo.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .help_when_truncated(titulo)
                        .min_w(0.0)
                        .grow(1.0),
                )
                .child(dato(l, *que))
        }))
        .children(h.ojo.clone().map(|o| dato(l, o).wrap().max_lines(0)))
}

/// Lo que se puede hacer con ella ahora: una sola cosa, y su vuelta atrás.
fn mando(
    s: &State,
    l: &Lienzo,
    (id, n): (u64, usize),
    f: &Propuesta,
    nombre: &str,
    llena: bool,
) -> Option<El> {
    let clave = |que: &str| format!("fuente-{id}-{n}-{que}");
    let con_color = |b: Button| {
        if llena {
            b.skin(principal(&l.k, &l.tk))
        } else {
            b
        }
    };
    let (anadir, deshacer) = (clave("anadir"), clave("deshacer"));
    Some(match &f.paso {
        Paso::Probando => return None,
        Paso::Probada(_) if f.la_tiene(s).is_some() => {
            let hecho = if f.puesta && f.probada().is_some_and(Hallazgo::es_adulta) {
                t!("Añadida: sale en «Adultos»")
            } else if f.puesta {
                t!("Añadida: ya se busca en ella")
            } else {
                t!("Ya la tienes")
            };
            let hecho = estado(l, &icons::HECHO, hecho, l.tk.ok)
                .role("status")
                .live_region(rune::LiveRegion::Polite);
            row()
                .gap(8.0)
                .items_center()
                .child(hecho)
                .children(f.puesta.then(|| {
                    Button::new(t!("Deshacer"))
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            nueva::deshacer(s, id, n);
                            tx.focus_when_shown(anadir.clone(), false);
                        })
                        .build(&l.k)
                        .label(crate::idioma::dicho(tf!("Deshacer: quitar {nombre}")))
                        .key(deshacer)
                }))
        }
        Paso::Probada(h) if h.es_adulta() && crate::adultos::apagado(s) => {
            Button::new(t!("Abrir ese ajuste"))
                .on_press(|s: &mut State| {
                    super::ajustes::abrir_por(s, super::ajustes::Apartado::Privacidad)
                })
                .build(&l.k)
                .key(clave("ajuste"))
        }
        Paso::Probada(h) if h.es_adulta() && crate::candado::tapado(s) => {
            Button::new(t!("Abrirlo"))
                .on_press(|s: &mut State| crate::candado::pedir(s, crate::candado::Para::Ver))
                .build(&l.k)
                .key(clave("candado"))
        }
        Paso::Probada(_) => con_color(Button::new(t!("Añadir")).icon(&icons::MAS))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                nueva::anadir(s, id, n);
                tx.focus_when_shown(deshacer.clone(), false);
            })
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Añadir {nombre}")))
            .key(anadir),
        Paso::DeSerie(_) => estado(l, &icons::HECHO, t!("Ya la tienes"), l.tk.ok)
            .role("status")
            .live_region(rune::LiveRegion::Polite),
        Paso::Seguir(_) => Button::new(t!("Seguirla"))
            .on_press(move |s: &mut State| nueva::seguir(s, id, n))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Seguir {nombre}")))
            .key(clave("seguir")),
        Paso::SeMuda(_) => row()
            .gap(8.0)
            .flex_wrap()
            .child(
                con_color(Button::new(t!("Buscar allí")))
                    .on_press(move |s: &mut State| nueva::mudarla(s, id, n))
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!(
                        "Buscar donde está ahora {nombre}"
                    )))
                    .key(clave("se-muda")),
            )
            .child(
                Button::new(t!("Dejarla como está"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| nueva::dejarla(s, id, n))
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!("Dejar {nombre} donde está")))
                    .key(clave("se-queda")),
            ),
        Paso::EnSuWeb { .. } => con_color(Button::new(t!("Abrir su web")))
            .on_press(move |s: &mut State| nueva::abrir_su_web(s, id, n))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Abrir la web de {nombre}")))
            .key(clave("su-web")),
        Paso::EsPersona(_) => con_color(Button::new(t!("Ir a su web")))
            .on_press(move |s: &mut State| nueva::entrar(s, id, n))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Ir a la web de {nombre}")))
            .key(clave("persona")),
        Paso::Entrar(_) | Paso::Usuario(_) => con_color(Button::new(t!("Entrar")))
            .on_press(move |s: &mut State| nueva::entrar(s, id, n))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Entrar en {nombre}")))
            .key(clave("entrar")),
        Paso::Fallo(_) | Paso::MasTarde { .. } => Button::new(t!("Probar otra vez"))
            .on_press(move |s: &mut State| nueva::probar_otra_vez(s, id, n))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Probar otra vez {nombre}")))
            .key(clave("otra-vez")),
    })
}
