//! Lo que va junto, junto: un título y, debajo, su superficie. Las rayas solo separan lo de dentro; entre un
//! bloque y otro hay aire. Un bloque nunca lleva otro.

use crate::idioma::text;
use rune::{El, col, row};

use super::Lienzo;
use super::piezas::{cuenta, grupo, letra_grande, linea};
use crate::formato;

/// El aire entre dos bloques, y el de dentro a los lados.
pub(super) const ENTRE: f32 = 24.0;
pub(super) const DENTRO: f32 = 14.0;

/// El nombre de lo que va junto y, si se cuenta, cuántos son.
#[derive(Clone, Copy)]
pub(crate) struct Titulo<'a> {
    dicho: &'a str,
    cuantos: Option<usize>,
}

impl<'a> From<&'a str> for Titulo<'a> {
    fn from(dicho: &'a str) -> Self {
        Self {
            dicho,
            cuantos: None,
        }
    }
}

impl<'a> From<&'a String> for Titulo<'a> {
    fn from(dicho: &'a String) -> Self {
        dicho.as_str().into()
    }
}

impl<'a> From<(&'a str, usize)> for Titulo<'a> {
    fn from((dicho, cuantos): (&'a str, usize)) -> Self {
        Self {
            dicho,
            cuantos: Some(cuantos),
        }
    }
}

impl Titulo<'_> {
    pub(super) fn pieza(self, l: &Lienzo) -> El {
        let nombre = grupo(l, self.dicho);
        match self.cuantos {
            None => nombre,
            Some(cuantos) => row()
                .gap(6.0)
                .items_baseline()
                .child(nombre)
                .child(cuenta(l, cuantos)),
        }
    }
}

/// La superficie sola, para lo que no son filas.
pub(super) fn superficie(l: &Lienzo) -> El {
    col()
        .w_full()
        .px(DENTRO)
        .radius(l.tk.r_card)
        .fill(l.tk.fill[0])
        .border(1.0, l.tk.line[0])
}

/// Un título y lo suyo debajo, sea lo que sea.
pub(super) fn titulado<'a>(l: &Lienzo, titulo: impl Into<Titulo<'a>>, dentro: El) -> El {
    let titulo = titulo.into();
    col()
        .key(format!("bloque-{}", titulo.dicho))
        .role("group")
        .label(crate::idioma::dicho(titulo.dicho.to_owned()))
        .w_full()
        .gap(8.0)
        .child(titulo.pieza(l).px(4.0))
        .child(dentro)
}

/// Lo mismo, con algo que hacer al lado del título.
pub(super) fn con_boton<'a>(
    l: &Lienzo,
    titulo: impl Into<Titulo<'a>>,
    boton: Option<El>,
    dentro: El,
) -> El {
    let cabecera = row()
        .w_full()
        .px(4.0)
        .gap(8.0)
        .items_center()
        .child(titulo.into().pieza(l).grow(1.0).min_w(0.0))
        .children(boton);
    col().w_full().gap(6.0).child(cabecera).child(dentro)
}

/// Un título y sus filas.
pub(crate) fn bloque<'a>(
    l: &Lienzo,
    titulo: impl Into<Titulo<'a>>,
    filas: impl IntoIterator<Item = El>,
) -> El {
    let mut dentro = superficie(l);
    for (i, fila) in filas.into_iter().enumerate() {
        if i > 0 {
            dentro = dentro.child(linea(l));
        }
        dentro = dentro.child(fila);
    }
    titulado(l, titulo, dentro)
}

/// «Etiqueta — valor» dentro de un bloque: la etiqueta, menor, para que mande el valor.
pub(super) fn par(l: &Lienzo, etiqueta: &str, valor: &str) -> El {
    // Un nombre con guiones bajos no tiene espacios por los que partirse.
    con_valor(
        l,
        etiqueta,
        text(formato::partible(&formato::juntas(valor))),
    )
}

/// El mismo, siempre en un renglón: para cifras, que caben al lado aunque la letra sea grande.
pub(super) fn par_corto(l: &Lienzo, etiqueta: &str, valor: &str) -> El {
    al_lado(l, etiqueta, a_su_ancho(l, text(valor.to_owned())))
}

/// El mismo, con un valor que se puede copiar: va tal cual, sin cortes escondidos.
pub(crate) fn par_que_se_copia(l: &Lienzo, etiqueta: &str, valor: &str) -> El {
    con_valor(l, etiqueta, text(valor.to_owned()).selectable(true))
}

/// El mismo, con un valor que hace algo al pulsarlo. `como` le pone lo que hace.
pub(super) fn par_que_se_pulsa(
    l: &Lienzo,
    etiqueta: &str,
    valor: &str,
    como: impl FnOnce(El) -> El,
) -> El {
    let valor = text(formato::juntas(valor))
        .font(l.k.ty.ui)
        .color(l.tk.tinta[0])
        .wrap_anywhere()
        .max_lines(4)
        // Va dentro de un botón: sin encoger, mide lo que su nombre entero y se sale del bloque.
        .min_w(0.0)
        .shrink();
    // El botón mide lo que su nombre, y no todo el renglón.
    let hueco = col().items_start().min_w(0.0).grow(1.0);
    renglon(l, etiqueta, hueco.child(como(valor).min_w(0.0)))
}

fn con_valor(l: &Lienzo, etiqueta: &str, valor: El) -> El {
    renglon(l, etiqueta, a_su_ancho(l, valor))
}

fn a_su_ancho(l: &Lienzo, valor: El) -> El {
    valor
        .font(l.k.ty.ui)
        .color(l.tk.tinta[0])
        .wrap_anywhere()
        .min_w(0.0)
        .grow(1.0)
}

fn renglon(l: &Lienzo, etiqueta: &str, valor: El) -> El {
    if letra_grande(l) {
        // Al lado, el valor se leería a una palabra por renglón.
        return col()
            .w_full()
            .py(l.aire(8.0))
            .gap(2.0)
            .child(
                text(etiqueta.to_owned())
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[2]),
            )
            .child(row().w_full().child(valor));
    }
    al_lado(l, etiqueta, valor)
}

fn al_lado(l: &Lienzo, etiqueta: &str, valor: El) -> El {
    row()
        .w_full()
        .py(l.aire(8.0))
        .gap(10.0)
        .items_baseline()
        .child(
            text(etiqueta.to_owned())
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[2])
                .w(l.k.text_size(108.0)),
        )
        .child(valor)
}
