//! Las carpetas que la persona tiene iguales en varios de sus Mac, y las que le proponen.

use crate::idioma::text;
use rune::{El, Tx, col, icon, row};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant};
use undaload_casa::iguales::{Igual, Marcha, Propuesta};

use super::super::Lienzo;
use super::super::bloques::{ENTRE, superficie};
use super::super::piezas::{dato, grupo, linea, principal};
use crate::icons;
use crate::iguales;
use crate::menus::{self, Sobre};
use crate::state::State;
use crate::vista::piezas::Dice as _;

/// Nada mientras no haya ninguna: quien no las usa no las ve.
pub(super) fn bloque(s: &State, l: &Lienzo) -> Option<El> {
    let todas = &s.casa.iguales;
    if todas.carpetas.is_empty() && todas.propuestas.is_empty() {
        return None;
    }
    let mut dentro = superficie(l).px(4.0);
    // Un solo botón lleno por pantalla: el de quien ya está esperando un sí o, si no hay nadie, el de la primera.
    let nadie = s.casa.gente.peticiones.is_empty();
    let propuestas = todas.propuestas.iter().enumerate();
    let filas = propuestas.map(|(i, p)| propuesta(s, l, p, nadie && i == 0));
    let filas = filas.chain(todas.carpetas.iter().map(|i| fila(s, l, i)));
    for (n, fila) in filas.enumerate() {
        if n > 0 {
            dentro = dentro.child(linea(l));
        }
        dentro = dentro.child(fila);
    }
    let cabeza = col()
        .w_full()
        .gap(3.0)
        .child(grupo(l, t!("Carpetas iguales")))
        .child(dato(l, iguales::que_son()).max_lines(0));
    let pieza = col().key("carpetas-iguales").w_full().gap(ENTRE / 2.0);
    Some(pieza.child(cabeza).child(dentro))
}

/// El dibujo, lo que se dice, los botones y su menú. En estrecho los botones van debajo de lo que se dice, a su altura.
pub(super) fn renglon(
    l: &Lienzo,
    dibujo: &'static rune::Icon,
    dichos: El,
    botones: Option<El>,
    menu: Option<El>,
) -> El {
    let (dichos, botones) = match botones {
        // El primero no lleva fondo: su texto empieza donde los de encima.
        Some(b) if l.compacto => (dichos.child(b.flex_wrap().ml(-14.0)), None),
        otros => (dichos, otros),
    };
    row()
        .w_full()
        .px(12.0)
        .py(l.aire(10.0))
        .gap(12.0)
        .items_center()
        .child(icon(dibujo, 20.0).color(l.tk.tinta[1]))
        .child(dichos.grow(1.0).min_w(0.0).gap(2.0))
        .child(
            row()
                .gap(4.0)
                .items_center()
                .children(botones)
                .children(menu),
        )
}

fn boton(
    l: &Lienzo,
    clave: String,
    nombre: &str,
    hacer: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    Button::new(crate::idioma::dicho(nombre.to_owned()))
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut State, tx: &mut Tx| hacer(s, tx))
        .build(&l.k)
        .key(clave)
}

/// Otro Mac suyo propone una: dónde va aquí lo elige la persona.
fn propuesta(s: &State, l: &Lienzo, p: &Propuesta, lleno: bool) -> El {
    let de = iguales::nombre_de(s, &p.de);
    let titulo = tf!("«{}», igual que en {de}", p.nombre);
    let debajo = match p.archivos {
        0 => t!("Está vacía. Elige dónde va en este Mac").to_owned(),
        1 => t!("Tiene un archivo. Elige dónde va en este Mac").to_owned(),
        n => tf!("Tiene {n} archivos. Elige dónde va en este Mac"),
    };
    let (si, no) = (p.id.clone(), p.id.clone());
    let elegir = Button::new(t!("Elegir dónde…"));
    let elegir = if lleno {
        elegir.skin(principal(&l.k, &l.tk))
    } else {
        elegir
    };
    let mandos = row()
        .gap(4.0)
        .child(boton(
            l,
            format!("igual-no-{no}"),
            t!("Ahora no"),
            move |s, _| iguales::no_quiero(s, no.clone()),
        ))
        .child(
            elegir
                .on_press(move |_: &mut State, tx: &mut Tx| iguales::aceptar(tx, si.clone()))
                .build(&l.k)
                .key(format!("igual-si-{}", p.id)),
        );
    renglon(
        l,
        &icons::CARPETA_MAS,
        dichos(l, titulo, debajo, false),
        Some(mandos),
        None,
    )
    .key(format!("igual-propuesta-{}", p.id))
    .role("status")
}

fn dichos(l: &Lienzo, titulo: String, debajo: String, mal: bool) -> El {
    let tinta = if mal { l.tk.warn } else { l.tk.tinta[2] };
    col()
        .child(
            text(titulo.clone())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .truncate()
                .help_when_truncated(titulo),
        )
        .child(
            text(debajo)
                .font(l.k.ty.text_small)
                .color(tinta)
                .wrap()
                .max_lines(0),
        )
}

fn fila(s: &State, l: &Lienzo, i: &Igual) -> El {
    let (dicho, mal) = iguales::como_va(s, i);
    let nombre = iguales::nombre(&i.ruta);
    let botones = || row().gap(4.0).items_center();
    let botones = if matches!(i.marcha, Marcha::SeQuitanMuchos { .. }) {
        let (si, no) = (i.id.clone(), i.id.clone());
        let suyos = botones()
            .child(boton(
                l,
                format!("igual-vuelven-{no}"),
                t!("Que vuelvan"),
                move |s, _| iguales::quitarlos(s, no.clone(), false),
            ))
            .child(
                Button::new(t!("Quitarlos también aquí"))
                    .on_press(move |s: &mut State| iguales::quitarlos(s, si.clone(), true))
                    .build(&l.k)
                    .key(format!("igual-quitar-{}", i.id)),
            );
        Some(suyos)
    } else if i.marcha == Marcha::EnPausa {
        let id = i.id.clone();
        Some(botones().child(boton(
            l,
            format!("igual-seguir-{id}"),
            t!("Seguir"),
            move |s, _| iguales::parar(s, id.clone(), false),
        )))
    } else if let Some(doble) = i.dobles.first().cloned() {
        Some(botones().child(boton(
            l,
            format!("igual-dobles-{}", i.id),
            t!("Ver las dos versiones"),
            move |_, tx| iguales::ensenar(tx, &doble),
        )))
    } else {
        None
    };
    let clave = format!("mas-igual-{}", i.id);
    let (suyo, ancla) = (Sobre::Igual(i.id.clone()), clave.clone());
    let menu = IconButton::new(&icons::MAS_OPCIONES)
        .variant(IconButtonVariant::GhostMuted)
        .dice_corto(t!("Más opciones"), tf!("Más opciones de {nombre}"))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            menus::abrir(s, suyo.clone(), ancla.clone(), tx);
        })
        .build(&l.k)
        .key(clave);
    let dichos = dichos(l, nombre, dicho, mal);
    renglon(l, &icons::CARPETA, dichos, botones, Some(menu))
        .key(format!("igual-{}", i.id))
        .on_secondary_press(menus::al_pulsar(Sobre::Igual(i.id.clone())))
}
