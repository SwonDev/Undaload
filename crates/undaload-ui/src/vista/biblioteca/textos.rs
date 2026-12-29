//! Lo que dice lo buscado por dentro: en qué documentos, subtítulos y fotos sale, y la frase.

use crate::idioma::text;
use rune::{El, GrowthSpec, Span, Tx, col, icon, rich, row};
use rune_kit::{Button, ButtonVariant};
use undaload_engines::textos::{ABRE, CIERRA, Hallado};

use crate::biblioteca::textos::{self, a_la_vista, salen_ademas};
use crate::biblioteca::{Clase, Ficha};
use crate::formato;
use crate::icons;
use crate::recuerdos::{self, Sale};
use crate::state::State;
use crate::vista::Lienzo;
use crate::vista::piezas::{Desliza as _, dato, margen};

/// Lo que mide una fila antes de medirla de verdad.
const FILA: f32 = 84.0;

/// Un sitio en el que sale.
enum Sitio {
    /// Un documento que lo dice tal cual.
    Dicho(Box<Ficha>, Hallado),
    /// Lo dicen sus subtítulos, se ve en la foto o lo cuenta con otras palabras.
    Ademas(Sale),
}

/// Los que lo dicen tal cual, delante; los que solo se parecen, al final.
fn sitios(s: &State) -> Vec<Sitio> {
    let dichos = a_la_vista(s)
        .into_iter()
        .map(|(f, h)| Sitio::Dicho(Box::new(f.clone()), h.clone()));
    let ademas = salen_ademas(s).into_iter().map(Sitio::Ademas);
    dichos.chain(ademas).collect()
}

/// «1 sitio», «12 sitios».
fn cuantos(n: usize) -> String {
    match n {
        1 => t!("1 sitio").to_owned(),
        n => tf!("{} sitios", formato::cantidad(n as u64)),
    }
}

/// Al pie de lo que se llama así: dentro de cuántos sale, y al revés cuando se están viendo esos.
pub(super) fn al_pie(s: &State, l: &Lienzo) -> Option<El> {
    let b = &s.biblioteca;
    let buscado = b.buscar.text.trim();
    let hay = a_la_vista(s).len() + salen_ademas(s).len();
    if buscado.is_empty() || hay == 0 || b.entradas.is_empty() {
        return None;
    }
    let dicho = if b.textos.viendo {
        tf!("Ver los que se llaman como «{buscado}»")
    } else {
        tf!("«{buscado}» sale por dentro en {}", cuantos(hay))
    };
    Some(
        row().w_full().px(margen(l)).py(6.0).child(
            Button::new(crate::idioma::dicho(dicho))
                .icon(if b.textos.viendo {
                    &icons::BIBLIOTECA
                } else {
                    &icons::LIBRO
                })
                .variant(ButtonVariant::Ghost)
                .on_press(textos::alternar)
                .build(&l.k)
                .key("por-dentro"),
        ),
    )
}

/// Dónde sale, con la frase.
pub(super) fn lista(s: &State, l: &Lienzo) -> El {
    let hay = sitios(s);
    let n = hay.len();
    let hay = std::rc::Rc::new(hay);
    let (claves, lienzo) = (std::rc::Rc::clone(&hay), l.clone());
    let dicho = tf!("Sale por dentro en {}", cuantos(n));
    col()
        .w_full()
        .h_full()
        .px(margen(l))
        .gap(6.0)
        .child(dato(l, dicho).live_region(rune::LiveRegion::Polite))
        .child(
            col()
                .key("donde-sale")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .deslizar(l)
                .child(
                    col()
                        .key("textos")
                        .w_full()
                        .role("list")
                        .label(t!("Dónde sale"))
                        .growth(GrowthSpec::default())
                        .virtual_rows(
                            n,
                            FILA,
                            move |_: &State, i| match &claves[i] {
                                Sitio::Dicho(f, _) => format!("texto-{}", f.e.id).into(),
                                Sitio::Ademas(h) => format!("sale-{}", h.clave).into(),
                            },
                            move |_: &State, i| match &hay[i] {
                                Sitio::Dicho(f, h) => una(&lienzo, f, h),
                                Sitio::Ademas(h) => sale(&lienzo, h),
                            },
                        ),
                ),
        )
}

fn una(l: &Lienzo, f: &Ficha, h: &Hallado) -> El {
    let (frase, negritas) = sin_marcas(&h.fragmento);
    let (id, sitio) = (h.elemento, h.sitio);
    let es_pdf =
        f.e.ruta
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("pdf"));
    let mut donde: Vec<String> = Vec::new();
    if es_pdf {
        donde.push(tf!("Página {}", sitio + 1));
    }
    match h.veces - 1 {
        0 => {}
        1 => donde.push(t!("en 1 sitio más").to_owned()),
        n => donde.push(tf!("en {} sitios más", formato::cantidad(n as u64))),
    }
    let donde = formato::mayuscula(&donde.join(t!(" y ")));
    let icono = if f.l.clase == Clase::Libros {
        &icons::LIBRO
    } else {
        &icons::DOCUMENTO
    };
    fila(l, icono, &f.l.titulo, (frase, negritas), donde)
        .on_press(move |s: &mut State, tx: &mut Tx| textos::abrir(s, id, sitio, tx))
}

/// Uno de los que salen además. Al pulsarlo se abre por ahí.
pub(in crate::vista) fn sale(l: &Lienzo, h: &Sale) -> El {
    let suyo = h.clone();
    let frase = (h.trozo.clone(), Vec::new());
    fila(l, h.icono(), &h.titulo, frase, h.donde.clone())
        .on_press(move |s: &mut State, tx: &mut Tx| recuerdos::abrir(s, &suyo, tx))
}

fn fila(
    l: &Lienzo,
    icono: &'static rune::Icon,
    titulo: &str,
    (frase, negritas): (String, Vec<Span>),
    donde: String,
) -> El {
    row()
        .w_full()
        .px(8.0)
        .py(10.0)
        .gap(12.0)
        .items_start()
        .radius(l.tk.r_ctl)
        .role("button")
        .label(crate::idioma::dicho(format!("{titulo}. {donde}. {frase}")))
        .focusable(true)
        .focus_ring(2.0, 0.0, l.tk.accent)
        .hover_fill(l.tk.fill[1])
        .child(icon(icono, 18.0).color(l.tk.tinta[1]))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(titulo.to_owned())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(
                    rich(frase, negritas)
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[1])
                        .max_lines(2),
                )
                .children((!donde.is_empty()).then(|| {
                    dato(l, donde)
                        .color(l.tk.tinta[2])
                        .font_features([(*b"tnum", 1)])
                })),
        )
}

/// La frase en una línea y qué partes son lo buscado.
fn sin_marcas(fragmento: &str) -> (String, Vec<Span>) {
    let (mut frase, mut negritas, mut desde) = (String::new(), Vec::new(), None);
    for c in fragmento.chars() {
        match c {
            ABRE => desde = Some(frase.len()),
            CIERRA => {
                if let Some(i) = desde.take() {
                    let mut suya = Span::new(i, frase.len());
                    suya.weight = Some(650.0);
                    negritas.push(suya);
                }
            }
            c if c.is_whitespace() => {
                if !frase.ends_with(' ') {
                    frase.push(' ');
                }
            }
            c => frase.push(c),
        }
    }
    (frase, negritas)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_frase_va_en_una_linea_y_se_sabe_que_se_buscaba() {
        let (frase, negritas) = sin_marcas("subió al\n \u{2}faró\u{3} y…");
        assert_eq!(frase, "subió al faró y…");
        let suya = &negritas[0];
        assert_eq!(&frase[suya.start as usize..suya.end as usize], "faró");
    }
}
