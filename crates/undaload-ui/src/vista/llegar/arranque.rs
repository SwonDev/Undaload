//! Qué arranca solo en este Mac. Aquí no hay ningún mando que cambie nada: se cambia en macOS.

use crate::errores::Sujeto;
use crate::idioma::text;
use rune::{El, Tx, col, icon, row};
use rune_kit::Button;
use undaload_brain::acciones::Panel;
use undaload_engines::arranque::{Arranque, Firmante};

use crate::formato;
use crate::icons;
use crate::llegar::arranque::{self, Visto};
use crate::llegar::iconos::la_app;
use crate::state::{State, Tono};
use crate::vista::Lienzo;
use crate::vista::dialogos::{Partes, con_salida};
use crate::vista::piezas::{Lado, dato, de_texto, esperando, estado, grupo};

pub(super) fn partes(s: &State, l: &Lienzo) -> Partes {
    let cuerpo = match &s.llegar.arranque {
        None => esperando(l, t!("Mirando qué arranca solo y quién lo firma")),
        Some(v) => visto(s, l, v),
    };
    (
        t!("Qué arranca solo en tu Mac"),
        t!("Solo se mira. Para quitar algo, usa la app que lo puso o los Ajustes del Sistema."),
        cuerpo,
        con_salida(
            l,
            t!("Cerrar"),
            Button::new(t!("Abrir Ítems de inicio"))
                .on_press(|s: &mut State| abrir_panel(s, Panel::Inicio))
                .build(&l.k)
                .label(t!("Abrir Ítems de inicio en los Ajustes del Sistema"))
                .key("abrir-items-de-inicio"),
        ),
    )
}

fn abrir_panel(s: &mut State, cual: Panel) {
    if !crate::sistema::abrir_panel(cual) {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("No se han podido abrir los Ajustes del Sistema"),
        );
    }
}

fn visto(s: &State, l: &Lienzo, v: &Visto) -> El {
    let nuevos = v.hay.iter().filter(|a| a.nuevo).count();
    let resumen = match (v.hay.len(), v.antes, nuevos) {
        (0, ..) => t!("No hay nada apuntado, aparte de lo de macOS.").to_owned(),
        (n, 0, _) => tf!("{n} en total. La próxima vez verás qué hay nuevo."),
        (n, antes, 0) => tf!(
            "{n} en total, y nada nuevo desde el {}.",
            formato::fecha(antes)
        ),
        (n, antes, nuevos) => tf!(
            "{n} en total, y {nuevos} {} desde el {}.",
            if nuevos == 1 {
                t!("nuevo")
            } else {
                t!("nuevos")
            },
            formato::fecha(antes)
        ),
    };
    col()
        .key("arranque")
        .w_full()
        .max_h((l.alto - 250.0).clamp(220.0, 560.0))
        .gap(12.0)
        .scroll(rune::ScrollSpec::default())
        .focusable(true)
        .label(t!("Lo que arranca solo"))
        .mask_fade_y(0.0, 0.05)
        .children(v.defensas.iter().map(|(d, puesta)| {
            let (nombre, dicho) = arranque::explicada(*d, *puesta);
            let (icono, tinta) = match puesta {
                Some(true) => (&icons::HECHO, l.tk.ok),
                Some(false) => (&icons::ALERTA, l.tk.warn),
                None => (&icons::DUDOSO, l.tk.tinta[2]),
            };
            let cual = arranque::panel(*d);
            row()
                .key(format!("defensa-{d:?}"))
                .role("group")
                .label(crate::idioma::dicho(format!("{nombre}: {dicho}")))
                .w_full()
                .gap(12.0)
                .items_center()
                .child(icon(icono, 17.0).color(tinta))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(text(nombre).font(l.k.ty.ui).color(l.tk.tinta[0]).wrap())
                        .child(dato(l, dicho).max_lines(0)),
                )
                .children((*puesta != Some(true)).then(|| {
                    de_texto(l, t!("Ver"), Lado::Derecho, |b| {
                        b.on_press(move |s: &mut State| abrir_panel(s, cual))
                    })
                        .label(crate::idioma::dicho(tf!("Ver «{nombre}» en los Ajustes del Sistema")))
                        .key(format!("ver-defensa-{d:?}"))
                }))
        }))
        .child(grupo(l, t!("Lo que se pone en marcha solo")).pt(8.0))
        .child(dato(l, resumen).max_lines(0))
        .children(v.hay.iter().map(|a| uno(s, l, a)))
        .child(
            dato(
                l,
                t!("No están las de macOS, que las sella Apple, ni las que cada app añade a «Ítems de inicio»: esas solo las enseña macOS."),
            )
            .max_lines(0)
            .pt(6.0),
        )
}

/// Una cosa en dos renglones: su icono, cómo se llama y cuándo arranca. Lo demás, al desplegarla.
fn uno(s: &State, l: &Lienzo, a: &Arranque) -> El {
    let firma = match &a.firmante {
        Firmante::Apple => t!("De Apple").to_owned(),
        Firmante::De(quien) => tf!("Lo firma {quien}"),
        Firmante::Nadie => t!("No lo firma nadie conocido").to_owned(),
        Firmante::NoEsta => t!("Su programa ya no está: no arranca nada").to_owned(),
        Firmante::NoSeSabe => t!("No se sabe qué programa es").to_owned(),
    };
    // Una sola marca, que junta los motivos para mirarlo.
    let sin_firma = matches!(a.firmante, Firmante::Nadie | Firmante::NoSeSabe);
    let marca = match (a.nuevo, sin_firma) {
        (true, true) => Some(t!("Nuevo y sin firma")),
        (true, false) => Some(t!("Nuevo")),
        (false, true) => Some(t!("Sin firma")),
        (false, false) => None,
    };
    let cuando = if a.apagado {
        t!("Apagado")
    } else {
        a.alcance.dicho()
    };
    // Lo que ya dice la marca no se repite.
    let linea = if sin_firma {
        cuando.to_owned()
    } else {
        format!("{cuando} · {}", formato::minuscula(&firma))
    };
    let nombre = arranque::nombre(a);
    let abierto = s.llegar.arranque_abierto.as_ref() == Some(&a.ficha);
    let (al_pulsar, ficha) = (a.ficha.clone(), a.ficha.clone());
    let fila = row()
        .key(format!("arranca-{}", a.ficha.display()))
        .role("button")
        .label(crate::idioma::dicho(format!(
            "{nombre}. {}{linea}",
            marca.map_or_else(String::new, |m| format!("{m}. "))
        )))
        .expanded(abierto)
        .w_full()
        .pr(8.0)
        .py(6.0)
        .gap(12.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[0])
        .on_press(move |s: &mut State| arranque::alternar(s, al_pulsar.clone()))
        .child(super::apps::icono(
            s,
            l,
            a.programa.as_deref().and_then(la_app),
            28.0,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(nombre.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(dato(l, linea).max_lines(0)),
        )
        .children(marca.map(|m| estado(l, &icons::ALERTA, m, l.tk.warn).shrink_by(0.0)))
        .child(
            icon(&icons::DESPLEGAR, 11.0)
                .color(l.tk.tinta[2])
                .rotate(if abierto {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                }),
        );
    let detalle = |que: String| {
        text(formato::partible(&que))
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[2])
            .wrap_anywhere()
    };
    col()
        .key(format!("lo-de-{}", a.ficha.display()))
        .w_full()
        .child(fila)
        .children(abierto.then(|| {
            col()
                .w_full()
                .pl(40.0)
                .pr(8.0)
                .pb(8.0)
                .gap(2.0)
                .items_start()
                .children(sin_firma.then(|| dato(l, firma).max_lines(0)))
                .child(dato(l, a.cuando.dicho()).max_lines(0))
                .child(detalle(a.nombre.clone()))
                .children(
                    a.programa
                        .as_ref()
                        .map(|p| detalle(formato::ruta_visible(p))),
                )
                .child(
                    de_texto(l, t!("Mostrar en el Finder"), Lado::Izquierdo, |b| {
                        b.on_press(move |s: &mut State, tx: &mut Tx| {
                            if let Err(e) = tx.reveal_path(&ficha) {
                                let dicho = crate::entregar::sin_abrir(&e);
                                s.avisar(Tono::Mal(Sujeto::archivo(&ficha)), dicho);
                            }
                        })
                    })
                    .label(crate::idioma::dicho(tf!("Mostrar {nombre} en el Finder")))
                    .key(format!("mostrar-arranque-{}", a.ficha.display())),
                )
        }))
}
