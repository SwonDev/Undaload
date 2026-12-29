//! Los títulos que aconseja el asistente: cada uno con su portada, por qué encaja, qué se baja y su botón.

use crate::idioma::text;
use rune::{El, Tx, col, row};
use rune_kit::{Button, ControlSize};
use undaload_sources::Category;

use super::piezas::{dato, principal};
use super::portadas::{self, Tema};
use super::{Lienzo, marea::olita, vistazo};
use crate::consejo::{Hallada, Propuestas};
use crate::estampas::{self, Foto};
use crate::state::State;
use crate::{caratulas, formato, icons, runtime};

/// Lado de la portada.
const PORTADA: f32 = 84.0;

pub(super) fn tarjetas(s: &State, l: &Lienzo, i: usize, c: &Propuestas) -> El {
    let cuantas = c.halladas.len();
    let clase = crate::consultor::categoria_de(c.pedido.clase).unwrap_or(Category::Otros);
    let lista = c.halladas.iter().enumerate();
    let mut caja = col()
        .key(format!("consejo-{i}"))
        .role("list")
        .label(t!("Lo que te propongo"))
        .w_full()
        .gap(10.0)
        .children(lista.map(|(n, h)| tarjeta(s, l, i, n, clase, h)));
    if c.mirando {
        let id = c.id;
        let dice = match cuantas {
            0 => t!("Comprobando los primeros").to_owned(),
            1 => t!("Va uno. Compruebo más").to_owned(),
            n => tf!("Van {n}. Compruebo más"),
        };
        caja = caja.child(
            row()
                .key("comprobando")
                .role("status")
                .live_region(rune::LiveRegion::Polite)
                .gap(10.0)
                .items_center()
                .child(olita(l))
                .child(dato(l, dice))
                .child(
                    Button::new(t!("Parar"))
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut State| crate::consejo::parar(s, id))
                        .build(&l.k)
                        .label(t!("Parar: me quedo con las que hay"))
                        .key("parar-consejo"),
                ),
        );
    }
    caja
}

fn tarjeta(s: &State, l: &Lienzo, i: usize, n: usize, clase: Category, h: &Hallada) -> El {
    let r = &h.resultado;
    let (nombre, consta, que_es) = (h.nombre(), h.consta(), h.que_es());
    let lado = l.k.text_size(PORTADA);
    // Con el nombre de la obra: el del archivo lleva el año, la calidad y quién lo subió.
    let foto = vistazo::suya(r).map_or(Foto::No, |url| caratulas::foto_de_fuera(s, url));
    let tema = Tema {
        foto,
        ..Tema::de(estampas::obra(clase, nombre), nombre)
    };
    let de_la_portada = r.clone();
    let portada = portadas::portada(s, l, tema, [lado, lado], l.tk.r_ctl)
        // Como si fuera su nombre, que toma el foco. Al abrirse la ficha la conversación se estrecha y las de arriba
        // crecen: pegada al final, la pulsada se iría por debajo de la cabecera.
        .on_press(move |s: &mut State, tx: &mut Tx| {
            tx.focus_in(
                format!("consejo-{i}-{n}"),
                format!("consejo-{i}-{n}-ver"),
                false,
            );
            s.al_final.mira_mas_arriba();
            tx.release_stick_bottom("charla");
            tx.scroll_into_view_in("charla", format!("consejo-{i}-{n}"));
            s.abrir_ficha(&de_la_portada);
        })
        .role("presentation")
        .a11y_hidden()
        .focusable(false);
    let abrir = r.clone();
    // Lo mismo que se ve, en su orden: quien lo maneja con la voz dice lo que lee.
    let constaba = consta.join(" · ");
    let baja = que_se_baja(h);
    let se_lee = [nombre, constaba.as_str(), que_es, baja.as_str()]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let texto = col()
        .key(format!("consejo-{i}-{n}-ver"))
        .role("button")
        .label(crate::idioma::dicho(se_lee))
        .description_static(t!("Enseña sus copias"))
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .gap(3.0)
        .on_press(move |s: &mut State| {
            s.abrir_ficha(&abrir);
        })
        .child(
            text(nombre.to_owned())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap()
                .max_lines(2),
        )
        .children((!constaba.is_empty()).then(|| dato(l, constaba.clone()).truncate()))
        .children((!que_es.is_empty()).then(|| {
            text(que_es.to_owned())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .wrap()
                .max_lines(3)
        }))
        .child(dato(l, baja).max_lines(0));
    let texto = super::elegida::marcada(s, r, texto);
    let cuerpo = row()
        .w_full()
        .gap(14.0)
        .items_start()
        .child(portada)
        .child(texto);
    let boton = boton(s, l, i, n, h);
    let caja = if l.compacto {
        col().gap(10.0)
    } else {
        row().gap(14.0).items_center()
    };
    let caja = caja
        .key(format!("consejo-{i}-{n}"))
        .role("listitem")
        .w_full()
        .px(12.0)
        .py(12.0)
        .radius(l.tk.r_card)
        .fill(l.tk.fill[if s.es_la_ficha(r) { 2 } else { 0 }])
        .border(1.0, l.tk.line[0]);
    if l.compacto {
        caja.child(cuerpo)
            .child(row().w_full().justify_end().child(boton))
    } else {
        caja.child(cuerpo.grow(1.0).flex_basis(0.0).min_w(0.0))
            .child(boton)
    }
}

/// Lo comprobado, con palabras de la app: cómo viene, cuánto ocupa y de dónde sale.
pub(crate) fn que_se_baja(h: &Hallada) -> String {
    let r = &h.resultado;
    let mut dice = h.en_mac.map_or_else(
        || crate::obra::como_viene(r),
        |va| vec![va.frase().to_owned()],
    );
    dice.extend(r.hit.size.map(formato::tamano));
    dice.push(match &r.proyecto {
        Some(p) if !p.autor.is_empty() => tf!("de {}", p.autor),
        _ => r.hit.source.label().to_owned(),
    });
    dice.join(" · ")
}

fn boton(s: &State, l: &Lienzo, i: usize, n: usize, h: &Hallada) -> El {
    let r = &h.resultado;
    if let Some(ya) = crate::descarga::en_que_quedo(s, r) {
        return dato(l, ya).max_lines(0).key(format!("consejo-{i}-{n}-ya"));
    }
    if let Some(web) = crate::programas::visto::solo_su_web(s, r) {
        return super::buscar::a_su_web(l, &web, false).key(format!("consejo-{i}-{n}-web"));
    }
    let suyo = r.clone();
    let boton = Button::new(t!("Descargar"))
        .icon(&icons::DESCARGA)
        .on_press(move |s: &mut State| runtime::descargar(s, &suyo));
    // Solo el primero va lleno: es el que mejor encaja. Con una ficha al lado, el lleno es el de ella.
    let boton = if n == 0 && s.ficha().is_none() {
        boton.skin(principal(&l.k, &l.tk))
    } else {
        boton
    };
    boton
        .build(&l.k)
        .label(crate::idioma::dicho(tf!("Descargar {}", h.nombre())))
        .key(format!("consejo-{i}-{n}-bajar"))
}
