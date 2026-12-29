//! Lo que se ha bajado y compartido desde el primer día, y mes a mes. Se abre tocando la gráfica de Descargas.

use crate::idioma::text;
use rune::{El, col, row};
use rune_kit::Progress;
use undaload_engines::estadisticas::{Punto, Totales};

use super::Lienzo;
use super::bloques::{self, superficie, titulado};
use super::dialogos::con_tope;
use super::marea::olita;
use super::piezas::{dato, letra_grande, linea};
use crate::formato;

/// Los meses que se enseñan: dos años.
pub const MESES: usize = 24;

pub(super) fn cuerpo(l: &Lienzo, totales: Option<&Totales>, meses: Option<&[Punto]>) -> El {
    let mut cuerpo = col().w_full().gap(20.0);
    if let Some(t) = totales {
        let pares = [
            (t!("Descargado"), formato::tamano(t.bajado)),
            (t!("Compartido"), formato::tamano(t.subido)),
            (
                t!("Devuelto"),
                tf!("{} veces lo descargado", formato::decimal(t.ratio)),
            ),
            (t!("Terminadas"), formato::cantidad(t.terminadas)),
        ];
        cuerpo = cuerpo.child(bloques::bloque(
            l,
            t!("Desde el primer día"),
            pares
                .iter()
                .map(|(que, valor)| bloques::par_corto(l, que, valor)),
        ));
    }
    cuerpo.child(match meses {
        None => row()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Sumando los meses"))),
        Some(meses) => titulado(l, t!("Por meses"), por_meses(l, meses)),
    })
}

fn por_meses(l: &Lienzo, meses: &[Punto]) -> El {
    let mayor = meses.iter().map(|m| m.bajado).max().unwrap_or(0).max(1) as f32;
    let debajo = l.compacto || letra_grande(l);
    let mut lista = col().w_full();
    for (i, m) in meses
        .iter()
        .rev()
        .filter(|m| m.bajado > 0 || m.subido > 0)
        .enumerate()
    {
        if i > 0 {
            lista = lista.child(linea(l));
        }
        let nombre = formato::mes_sin_hora(m.inicio);
        let (bajado, subido) = (formato::tamano(m.bajado), formato::tamano(m.subido));
        let compartido = || dato(l, tf!("{subido} compartidos")).font_features([(*b"tnum", 1)]);
        lista = lista.child(
            col()
                .key(format!("mes-{}", m.inicio))
                .role("listitem")
                .label(crate::idioma::dicho(tf!(
                    "{nombre}: {bajado} descargados y {subido} compartidos"
                )))
                .w_full()
                .py(8.0)
                .gap(6.0)
                .child(
                    row()
                        .w_full()
                        .gap(10.0)
                        .items_baseline()
                        // Con la letra grande, los gigas pasan debajo del mes antes que pisarlo.
                        .flex_wrap()
                        .child(text(nombre).font(l.k.ty.ui).color(l.tk.tinta[0]).grow(1.0))
                        .children((!debajo).then(compartido))
                        .child(
                            text(tf!("{bajado} descargados"))
                                .font(l.k.ty.ui)
                                .color(l.tk.tinta[0])
                                .font_features([(*b"tnum", 1)]),
                        ),
                )
                .child(
                    Progress::new(Some(m.bajado as f32 / mayor))
                        .height(3.0)
                        .color(l.tk.accent)
                        .build(&l.k)
                        .w_full()
                        .a11y_hidden(),
                )
                // En estrecho no cabe al lado del mes.
                .children(debajo.then(compartido)),
        );
    }
    superficie(l).child(
        con_tope(l, lista, 320.0)
            .role("list")
            .label(t!("Lo descargado y lo compartido cada mes")),
    )
}
