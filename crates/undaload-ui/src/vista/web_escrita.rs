//! Lo que sale debajo del buscador mientras se escribe: qué hacer con una dirección web o, si no lo es, lo que se sugiere.

use crate::idioma::text;
use rune::{Align, El, Side, col, icon, row};
use undaload_navega::direccion;
use undaload_sources::category::Category;

use super::Lienzo;
use super::buscar::{ancho_de_la_caja, icono_de_categoria};
use super::piezas::cristal;
use crate::icons;
use crate::state::{Pantalla, State};
use crate::sugerencias::{self, De};
use crate::web_escrita::{self, Hacer};

const ANCHO: f32 = 460.0;

/// En estrecho, el buscador solo está en su sección.
fn hay_buscador(s: &State, l: &Lienzo) -> bool {
    !l.compacto || s.pantalla == Pantalla::Buscar
}

/// Una línea de la lista, con lo que hace al pulsarla. Lo de dentro lo pone cada una.
fn linea(
    l: &Lienzo,
    v: &Lienzo,
    i: usize,
    elegida: bool,
    dicho: String,
    dibujo: &'static rune::Icon,
    hacer: impl Fn(&mut State) + 'static,
) -> El {
    let fila = row()
        .key(format!("web-escrita-{i}"))
        .role("option")
        .a11y_selected(elegida)
        .label(crate::idioma::dicho(dicho))
        .w_full()
        .h(l.fila(34.0))
        .px(10.0)
        .gap(10.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .tab_index(-1)
        // Al pulsarla el campo no pierde el teclado: si no, la lista se iría antes de hacer nada.
        .keeps_text_selection()
        .on_press(hacer)
        .child(icon(dibujo, 16.0).color(v.tk.tinta[1]));
    if elegida {
        fila.fill(v.tk.fill[2])
    } else {
        fila.hover_fill(v.tk.fill[1])
    }
}

/// La lista, colgada del campo. Donde no cabe holgada va a ras de la caja del buscador, de lado a lado.
fn colgada(
    s: &State,
    l: &Lienzo,
    v: &Lienzo,
    dicho: &'static str,
    elegida: Option<usize>,
    lineas: Vec<El>,
) -> El {
    /// Lo que entra el campo en su caja, por los dos lados.
    const ENTRA: f32 = 36.0;
    let caja = ancho_de_la_caja(s, l);
    let a_ras = l.compacto && caja < ANCHO + ENTRA;
    let lista = col()
        .key("web-escrita")
        .role("listbox")
        .active_descendant(format!("web-escrita-{}", elegida.unwrap_or_default()))
        .label(dicho)
        .w(if a_ras { caja } else { ANCHO })
        .padding(6.0)
        .gap(2.0)
        .children(lineas);
    // Siempre a la misma altura. Antes de buscar, debajo del campo la caja sigue con las categorías.
    let (de, lado, hueco) = match (a_ras, s.busqueda.is_none()) {
        (false, _) => ("campo", Align::Start, 12.0),
        (true, true) => ("campo", Align::Center, 12.0),
        (true, false) => ("caja-cabecera", Align::Start, 6.0),
    };
    cristal(v, lista).anchored_fit(de, Side::Bottom, lado, hueco)
}

/// Qué hacer con una dirección web.
pub(super) fn capa(s: &State, l: &Lienzo) -> Option<El> {
    if !hay_buscador(s, l) {
        return None;
    }
    let sitio = direccion::sitio(s.web_escrita.url.as_deref()?)?;
    let v = &l.en_vidrio();
    let suyas = s.web_escrita.propuestas(&s.consulta.text);
    let lineas = suyas.into_iter().enumerate().map(|(i, que)| {
        let dibujo = match que {
            Hacer::Abrir => &icons::MUNDO,
            Hacer::Bajar => &icons::DESCARGA,
            Hacer::Buscar => &icons::LUPA,
            Hacer::Anadir => &icons::MAS,
        };
        let dice = que.dice();
        let elegida = s.web_escrita.elegida == Some(i);
        let hacer = move |s: &mut State| web_escrita::hacer(s, que);
        linea(l, v, i, elegida, format!("{dice}: {sitio}"), dibujo, hacer)
            .child(
                text(dice)
                    .font(l.k.ty.ui)
                    .color(v.tk.tinta[0])
                    .shrink_by(0.0),
            )
            .children((que == Hacer::Abrir).then(|| {
                text(sitio.clone())
                    .font(l.k.ty.text_small)
                    .color(v.tk.tinta[1])
                    // De un nombre largo importa el final: es de quién es.
                    .truncate_head()
                    .grow(1.0)
                    .min_w(0.0)
            }))
    });
    let dicho = t!("Qué hacer con esta dirección");
    Some(colgada(
        s,
        l,
        v,
        dicho,
        s.web_escrita.elegida,
        lineas.collect(),
    ))
}

/// Lo que se sugiere con lo escrito.
pub(super) fn sugeridas(s: &State, l: &Lienzo) -> Option<El> {
    let suyas = &s.sugerencias;
    if suyas.lista.is_empty() || !hay_buscador(s, l) {
        return None;
    }
    let v = &l.en_vidrio();
    let lineas = suyas.lista.iter().enumerate().map(|(i, una)| {
        let dibujo = match una.de {
            De::Reciente => &icons::RELOJ,
            De::Seguida => icono_de_categoria(Some(Category::Tv))[0],
            De::Conocida(clase, _) => icono_de_categoria(Some(clase))[0],
        };
        let nota = sugerencias::nota(&una.de);
        let elegida = suyas.elegida == Some(i);
        let dicho = format!("{}: {nota}", una.texto);
        let hacer = move |s: &mut State| sugerencias::buscar(s, i);
        linea(l, v, i, elegida, dicho, dibujo, hacer)
            .child(
                text(una.texto.clone())
                    .font(l.k.ty.ui)
                    .color(v.tk.tinta[0])
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                text(nota)
                    .font(l.k.ty.text_small)
                    .color(v.tk.tinta[1])
                    .shrink_by(0.0),
            )
    });
    let dicho = t!("Sugerencias");
    Some(colgada(s, l, v, dicho, suyas.elegida, lineas.collect()))
}
