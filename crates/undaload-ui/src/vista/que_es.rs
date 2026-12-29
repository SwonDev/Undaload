//! Qué es un archivo que la app no enseña y qué se puede hacer con él. El cuadro y la ficha del visor se hacen
//! con las mismas piezas: quién es, un bloque con lo que hay que saber y a qué se pasa.

use crate::idioma::text;
use rune::{Color, El, LiveRegion, TextStyle, col, icon, row};
use rune_kit::Button;

use super::Lienzo;
use super::biblioteca::ficha_pulsable;
use super::bloques::superficie;
use super::dialogos::{Partes, con_salida};
use super::marea::olita;
use super::piezas::{dato, linea, peligro, principal};
use super::trama::{Agua, tramado};
use crate::que_es::{self, Asunto, Riesgo};
use crate::state::State;

/// Lado del icono: en el cuadro y en el visor.
const EN_EL_CUADRO: f32 = 60.0;
const EN_EL_VISOR: f32 = 84.0;

/// Dónde se enseña.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sitio {
    Cuadro,
    Visor,
}

/// Su icono, qué es y cómo se llama.
pub(crate) fn cabeza(s: &State, l: &Lienzo, a: &Asunto, sitio: Sitio) -> El {
    let nombre = a.ruta.file_name().unwrap_or_default().to_string_lossy();
    let (lado, letra) = match sitio {
        Sitio::Cuadro => (EN_EL_CUADRO, l.k.text(TextStyle::new(17.0, 600.0))),
        Sitio::Visor => (EN_EL_VISOR, l.k.text(TextStyle::new(24.0, 700.0).lh(30.0))),
    };
    // Con riesgo, el agua lleva su color; sin él, la de la marea.
    let agua = tinta(l, a.riesgo()).map_or(Agua::Marea, Agua::De);
    let mut dicho = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(
            text(que_es::titulo(a))
                .role("heading")
                .font(letra)
                .color(l.tk.tinta[0])
                .wrap(),
        )
        // En el visor ya está arriba, junto a la flecha de volver.
        .children((sitio == Sitio::Cuadro).then(|| {
            text(nombre.into_owned())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .wrap_anywhere()
                .max_lines(2)
        }));
    if let Some(aparte) = que_es::por_que_no_lo_dice(a) {
        dicho = dicho.child(
            text(aparte)
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[2])
                .wrap(),
        );
    }
    row()
        .w_full()
        .gap(16.0)
        .items_center()
        .child(tramado(
            s,
            l,
            que_es::dibujo(a),
            l.k.text_size(lado),
            l.tk.tinta[0],
            (1.0, agua),
            &nombre_de_trama(a),
        ))
        .child(dicho)
}

/// El color de un riesgo: ámbar si pide cuidado, rojo si ya se sabe malo.
fn tinta(l: &Lienzo, riesgo: Riesgo) -> Option<Color> {
    match riesgo {
        Riesgo::Ninguno => None,
        Riesgo::Cuidado => Some(l.tk.warn),
        Riesgo::Malware => Some(l.tk.bad),
    }
}

fn nombre_de_trama(a: &Asunto) -> String {
    format!("que-es-{}", a.ruta.display())
}

/// Lo que hay que saber, en un solo bloque.
pub(crate) fn bloque(l: &Lienzo, a: &Asunto) -> El {
    let mut dentro = superficie(l).role("list").label(t!("Lo que hay que saber"));
    if a.mirando {
        return dentro.child(
            row()
                .w_full()
                .py(l.aire(12.0))
                .gap(12.0)
                .items_center()
                .child(olita(l))
                .child(dato(l, t!("Mirándolo por dentro"))),
        );
    }
    for (i, r) in que_es::renglones(a).into_iter().enumerate() {
        if i > 0 {
            dentro = dentro.child(linea(l));
        }
        let color = tinta(l, r.riesgo).unwrap_or(l.tk.tinta[2]);
        let mut dicho = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(text(r.dicho).font(l.k.ty.ui).color(l.tk.tinta[0]).wrap());
        if let Some(detalle) = r.detalle {
            dicho = dicho.child(
                text(detalle)
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[2])
                    .wrap(),
            );
        }
        dentro = dentro.child(
            row()
                .key(format!("que-es-{i}"))
                .role("listitem")
                .w_full()
                .py(l.aire(11.0))
                .gap(12.0)
                .items_center()
                .child(icon(r.icono, 18.0).color(color))
                .child(dicho),
        );
    }
    dentro
}

/// A qué se pasa desde aquí: se pulsa y se hace ya.
fn formatos(l: &Lienzo, a: &Asunto) -> Option<El> {
    let salidas = que_es::salidas(a);
    if salidas.is_empty() {
        return None;
    }
    let fichas = salidas.into_iter().map(|(nombre, salida)| {
        ficha_pulsable(l, nombre, false)
            .label(crate::idioma::dicho(tf!("Pasarlo a {nombre}")))
            .focusable(true)
            .key(format!("pasar-a-{nombre}"))
            .on_press(move |s: &mut State| que_es::pasar_el_del_cuadro(s, salida))
    });
    Some(
        col()
            .w_full()
            .gap(8.0)
            .child(dato(l, t!("Hacer una copia en")))
            .child(row().w_full().gap(6.0).flex_wrap().children(fichas)),
    )
}

/// Lo que va en el cuadro. Su cabecera la pone [`cabeza`].
pub(super) fn cuadro(s: &State, l: &Lienzo, a: &Asunto) -> Partes {
    let cuerpo = col()
        .w_full()
        .gap(18.0)
        .live_region(LiveRegion::Polite)
        .child(bloque(l, a))
        .children(formatos(l, a))
        .children((!a.mirando).then(|| super::llegar::opinion::en_la_ficha(s, l, &a.ruta)));
    let boton = |nombre: String| {
        // Quitarlo es lo que toca, y lo que quita algo va en rojo aquí también.
        let aspecto = if a.riesgo() == Riesgo::Malware {
            peligro(&l.k)
        } else {
            principal(&l.k, &l.tk)
        };
        Button::new(crate::idioma::dicho(nombre))
            .skin(aspecto)
            // El malware no espera a que se sepa qué más es.
            .disabled(a.mirando && a.riesgo() != Riesgo::Malware)
            .on_press(|s: &mut State, tx: &mut rune::Tx| que_es::seguir(s, tx))
            .build(&l.k)
            .key("que-es-seguir")
    };
    let pie = match que_es::verbo(a) {
        Some(verbo) => con_salida(l, t!("Cerrar"), boton(verbo)),
        // Seguir sin nada que hacer es cerrarlo.
        None => row()
            .w_full()
            .justify_end()
            .child(boton(t!("Cerrar").to_owned())),
    };
    (t!("Qué es este archivo"), "", cuerpo, pie)
}
