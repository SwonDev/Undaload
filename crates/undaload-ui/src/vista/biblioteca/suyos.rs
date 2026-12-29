//! «Corregir título y autor»: lo que se sabe, en campos, y cómo se llama de verdad si se busca.

use crate::idioma::text;
use rune::{El, TextEdit, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, TextInput};
use undaload_sources::fichas::ediciones::Edicion;

use crate::biblioteca::Clase;
use crate::biblioteca::acciones::Cuadro;
use crate::biblioteca::suyos::{self, Correccion};
use crate::formato;
use crate::icons;
use crate::state::{Dialogo, State};
use crate::vista::Lienzo;
use crate::vista::dialogos::{Partes, botones, hueco};
use crate::vista::piezas::{ayuda, dato, principal};

type Cual = fn(&mut Correccion) -> &mut TextEdit;

fn campo(l: &Lienzo, clave: &'static str, nombre: &'static str, t: &TextEdit, cual: Cual) -> El {
    let campo = TextInput::new(t)
        .plain()
        .label(crate::idioma::dicho(nombre))
        .placeholder(ayuda(nombre))
        .width(None)
        .on_edit(move |s: &mut State| match &mut s.dialogo {
            Some(Dialogo::Biblioteca(Cuadro::Suyo(c))) => cual(c),
            _ => &mut s.biblioteca.buscar,
        })
        .on_submit(|s: &mut State, _: &mut Tx| suyos::guardar(s))
        .build(&l.k)
        .key(clave);
    hueco(l, campo)
}

pub(super) fn corregir(s: &State, l: &Lienzo, c: &Correccion) -> Partes {
    let (titulo, autor) = match c.clase {
        Clase::Musica => (t!("Disco"), t!("Quién lo canta")),
        Clase::Comics => (t!("Serie"), t!("Quién lo hizo")),
        _ => (t!("Título"), t!("Quién lo escribe")),
    };
    let uno = c.ids.len() == 1;
    let buscar = Button::new(t!("Buscar"))
        .icon(&icons::LUPA)
        .on_press(suyos::buscar)
        .build(&l.k)
        .key("suyo-buscar");
    let numero = (uno && c.clase != Clase::Musica).then(|| {
        el().w(l.k.text_size(110.0))
            .child(campo(l, "suyo-numero", t!("Número"), &c.numero, |c| {
                &mut c.numero
            }))
    });
    let de_una_serie = (c.clase == Clase::Libros).then(|| {
        el().grow(1.0).min_w(0.0).child(campo(
            l,
            "suyo-saga",
            t!("Serie, si es de una"),
            &c.saga,
            |c| &mut c.saga,
        ))
    });
    let detras = (de_una_serie.is_some() || numero.is_some()).then(|| {
        row()
            .w_full()
            .gap(8.0)
            .children(de_una_serie)
            .children(numero)
    });
    // De los cómics no hay una ficha pública abierta que sirva.
    let se_busca = c.clase != Clase::Comics;
    let cuerpo = col()
        .w_full()
        .gap(10.0)
        .child(campo(l, "suyo-titulo", titulo, &c.titulo, |c| {
            &mut c.titulo
        }))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(el().grow(1.0).min_w(0.0).child(campo(
                    l,
                    "suyo-autor",
                    autor,
                    &c.autor,
                    |c| &mut c.autor,
                )))
                .children(se_busca.then_some(buscar)),
        )
        .children(detras)
        .children(se_busca.then(|| halladas(l, c)))
        .children(suyos::corregidos(s, &c.ids).then(|| {
            Button::new(t!("Volver a lo que dice el archivo"))
                .variant(ButtonVariant::Ghost)
                .on_press(suyos::quitar)
                .build(&l.k)
                .key("suyo-quitar")
        }));
    let guardar = Button::new(t!("Guardar"))
        .skin(principal(&l.k, &l.tk))
        .on_press(suyos::guardar)
        .build(&l.k)
        .key("aceptar-biblioteca");
    (
        t!("Corregir título y autor"),
        t!("Se cambia aquí, en tu Biblioteca. El archivo no se toca, y se puede deshacer."),
        cuerpo,
        botones(l, guardar),
    )
}

fn halladas(l: &Lienzo, c: &Correccion) -> El {
    let caja = col()
        .key("ediciones")
        .w_full()
        .min_h(l.k.text_size(72.0))
        .gap(2.0);
    let quien = if c.clase == Clase::Musica {
        "MusicBrainz"
    } else {
        t!("Open Library")
    };
    if c.buscado.is_none() {
        let dicho =
            tf!("Su título no sale de este Mac hasta que pulses Buscar: se pregunta a {quien}.");
        return caja.child(dato(l, dicho).max_lines(0));
    }
    match &c.hallados {
        None => caja.child(
            row()
                .gap(10.0)
                .items_center()
                .child(crate::vista::marea::olita(l))
                .child(dato(l, t!("Buscando"))),
        ),
        Some(Err(e)) => {
            let dicho = tf!("{}. Puedes escribirlo tú.", formato::mayuscula(e));
            caja.child(dato(l, dicho).max_lines(0))
        }
        Some(Ok(v)) if v.is_empty() => caja.child(
            dato(
                l,
                t!("No sale ninguno. Prueba con menos palabras o sin quién lo hizo."),
            )
            .max_lines(0),
        ),
        Some(Ok(v)) => caja.children(v.iter().take(5).enumerate().map(|(i, e)| una(l, i, e))),
    }
}

fn una(l: &Lienzo, i: usize, e: &Edicion) -> El {
    let suya = e.clone();
    let año = e.año.map(|a| a.to_string());
    let detras: Vec<&str> = [Some(e.autor.as_str()), año.as_deref()]
        .into_iter()
        .flatten()
        .filter(|t| !t.is_empty())
        .collect();
    let detras = detras.join(" · ");
    row()
        .key(format!("edicion-{i}"))
        .role("button")
        .label(crate::idioma::dicho(tf!("Es {}, {detras}", e.titulo)))
        .focusable(true)
        .focus_ring(2.0, 0.0, l.tk.accent)
        .w_full()
        .min_h(l.k.text_size(34.0))
        .px(10.0)
        .gap(10.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[1])
        .on_press(move |s: &mut State| suyos::elegir(s, &suya))
        .child(
            text(e.titulo.clone())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .truncate()
                .max_w(260.0),
        )
        .child(dato(l, detras).truncate().grow(1.0).min_w(0.0))
}
