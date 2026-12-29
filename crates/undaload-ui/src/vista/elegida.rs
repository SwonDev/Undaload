//! La que se ha elegido entre lo encontrado: su portada, sus datos y su botón, juntos. Lo demás, plegado debajo.

use crate::idioma::text;
use rune::{El, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant};

use super::buscar::fila;
use super::entera::{HOLGADA, gente, medidas_de_cabecera, titular};
use super::piezas::{dato, principal};
use super::resultados::leyenda;
use super::{Lienzo, vistazo};
use crate::dictamen::Dictamen;
use crate::encontrar::{self, Veredicto};
use crate::state::{Mensaje, Resultado, State};
use crate::{formato, icons, obra, runtime};

/// «1080p · Castellano · 4,2 GB».
pub(super) fn como_y_cuanto(r: &Resultado) -> String {
    lo_que_se_sabe(r).collect::<Vec<_>>().join(" · ")
}

fn lo_que_se_sabe(r: &Resultado) -> impl Iterator<Item = String> {
    let como = obra::como_viene(r);
    // De «Muy buena · 1080p» basta lo último.
    let cortos = como
        .into_iter()
        .map(|c| c.rsplit(" · ").next().unwrap_or(&c).to_owned());
    cortos.chain(r.hit.size.map(formato::tamano))
}

/// «1080p · Castellano · 4,2 GB · 64 personas la comparten».
fn datos(r: &Resultado) -> String {
    lo_que_se_sabe(r)
        .chain(gente(r.hit.seeders).map(|n| r.y_segun_quien(n)))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// De quién viene o, si es un proyecto, qué hace.
fn de_donde(r: &Resultado) -> String {
    let fuente = r.hit.source.label();
    let hace = r
        .proyecto
        .as_ref()
        .and_then(crate::programas::visto::que_hace);
    match hace {
        Some(hace) => format!("{hace} · {fuente}"),
        None => fuente.to_owned(),
    }
}

/// Para quien va de oído: es la que se está viendo al lado.
pub(super) fn marcada(s: &State, r: &Resultado, pieza: El) -> El {
    if s.es_la_ficha(r) {
        pieza.current(rune::Current::True)
    } else {
        pieza
    }
}

/// El de la obra, si se sabe por la conversación. El de la copia lleva de todo: «[Clásicos 01] Verne, Jules - …».
fn nombre(s: &State, r: &Resultado) -> String {
    crate::directo::como_se_llama(s, r).unwrap_or_else(|| obra::de_resultado(r))
}

fn abrir(s: &mut State, r: &Resultado) {
    s.abrir_ficha(r);
}

/// La elegida, con el botón de bajarla y, si los hay, los `pasos` que van a su lado.
pub(super) fn elegida(
    s: &State,
    l: &Lienzo,
    i: usize,
    r: &Resultado,
    v: &Veredicto,
    (ancho, pasos): (f32, Option<El>),
) -> El {
    let (lado, cuerpo) = medidas_de_cabecera(ancho);
    let de_la_portada = r.clone();
    // Quien va de oído o con el teclado ya tiene el título, que hace lo mismo.
    let portada = vistazo::portada_sin_nombre(s, l, r, [lado, lado], l.tk.r_card)
        // Como si fuera su título, que toma el foco, y sin perderla de vista al estrecharse la conversación.
        .on_press(move |s: &mut State, tx: &mut Tx| {
            tx.focus_in(format!("elegida-{i}"), format!("elegida-{i}-ver"), false);
            s.al_final.mira_mas_arriba();
            tx.release_stick_bottom("charla");
            tx.scroll_into_view_in("charla", format!("elegida-{i}"));
            abrir(s, &de_la_portada);
        })
        .role("presentation")
        .a11y_hidden()
        .focusable(false);
    let (titulo, datos, pero) = (nombre(s, r), datos(r), v.dictamen.pero());
    // Nadie ha abierto el archivo: de dónde sale lo que se dice de él, para quien lo quiera saber.
    let segun = obra::segun_quien(std::iter::once(r));
    let donde = de_donde(r);
    let se_lee: Vec<&str> = [
        titulo.as_str(),
        pero.as_deref().unwrap_or("").trim_end_matches('.'),
        datos.as_str(),
        donde.as_str(),
    ]
    .into_iter()
    .chain(segun)
    .filter(|t| !t.is_empty())
    .collect();
    let suyo = r.clone();
    let lineas = col()
        .key(format!("elegida-{i}-ver"))
        .role("button")
        .label(crate::idioma::dicho(se_lee.join(". ")))
        .description_static(t!("Abre su ficha"))
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .radius(l.tk.r_chip)
        .on_press(move |s: &mut State| abrir(s, &suyo))
        .child(titular(l, &titulo, cuerpo))
        .children(pero.map(|p| text(p).font(l.k.ty.ui_medium).color(l.tk.tinta[0]).wrap()))
        .children((!datos.is_empty()).then(|| {
            let datos = text(formato::juntas(&datos))
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .wrap();
            match segun {
                Some(segun) => datos.help(segun),
                None => datos,
            }
        }))
        .child(dato(l, donde).wrap().max_lines(2));
    let lineas = marcada(s, r, lineas);
    let botones = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(boton(s, l, i, r, v))
        .children(pasos);
    let caja = if ancho >= HOLGADA {
        row().gap(20.0).items_start().child(portada).child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(12.0)
                .child(lineas)
                .child(botones),
        )
    } else {
        col()
            .gap(14.0)
            .child(
                row()
                    .w_full()
                    .gap(14.0)
                    .items_start()
                    .child(portada)
                    .child(lineas.grow(1.0)),
            )
            .child(botones)
    };
    // Con su ficha al lado se marca como las filas de debajo, sin moverse de su sitio.
    let marca = s.es_la_ficha(r).then(|| {
        el().key("marca-de-la-ficha")
            .pin(Some(-12.0), Some(-10.0), Some(-12.0), Some(-10.0))
            .radius(l.tk.r_card)
            .fill(l.tk.fill[2])
            .inert()
            .a11y_hidden()
    });
    el().key(format!("elegida-{i}"))
        .w_full()
        .children(marca)
        .child(caja.w_full())
}

/// Bajarla o, si ya se ha pedido, cómo va.
fn boton(s: &State, l: &Lienzo, i: usize, r: &Resultado, v: &Veredicto) -> El {
    if let Some(ya) = crate::descarga::en_que_quedo(s, r) {
        return dato(l, ya).max_lines(0).key(format!("elegida-{i}-ya"));
    }
    if let Some(web) = crate::programas::visto::solo_su_web(s, r) {
        return super::buscar::a_su_web(l, &web, false).key(format!("elegida-{i}-web"));
    }
    let suya = r.clone();
    // El color es para lo que se da por bueno, y con una ficha al lado lo lleva el botón de ella.
    let segura = matches!(v.dictamen, Dictamen::Es { .. });
    let lleno = segura && s.ficha().is_none();
    let boton = Button::new(if segura {
        t!("Descargar")
    } else {
        t!("Descargarla de todas formas")
    })
    .icon(&icons::DESCARGA)
    .on_press(move |s: &mut State| runtime::descargar(s, &suya));
    let boton = if lleno {
        boton.skin(principal(&l.k, &l.tk))
    } else {
        boton
    };
    let boton = boton.build(&l.k).key(format!("descargar-primera-{i}"));
    // Al lado puede estar el de la ficha, que descarga otra: de oído se distinguen por lo que descargan.
    if segura {
        boton.label(crate::idioma::dicho(tf!("Descargar {}", nombre(s, r))))
    } else {
        boton
    }
}

/// El botón que enseña o recoge las otras mejores.
pub(super) fn las_otras(l: &Lienzo, i: usize, cuantas: usize, abiertas: bool) -> El {
    let nombre = if cuantas == 1 {
        t!("Otra opción").to_owned()
    } else {
        tf!("Otras {cuantas} opciones")
    };
    Button::new(crate::idioma::dicho(nombre))
        .variant(ButtonVariant::Ghost)
        .trailing_with(move |tinta| {
            let punta = if abiertas {
                &icons::PUNTA_ARRIBA
            } else {
                &icons::PUNTA_ABAJO
            };
            icon(punta, 14.0).color(tinta)
        })
        .on_press(move |s: &mut State| encontrar::alternar_otras(s, i))
        .build(&l.k)
        .expanded(abiertas)
        .key(format!("otras-{i}"))
}

/// Las otras mejores, en filas como las de Buscar.
pub(super) fn filas(s: &State, l: &Lienzo, i: usize, m: &Mensaje, ancho: f32) -> El {
    let alto = l.fila(48.0);
    let otras = m.resultados.get(1..).unwrap_or_default();
    col()
        .key(format!("las-otras-{i}"))
        .w_full()
        .gap(10.0)
        .child(
            // El relleno de la fila queda fuera: los títulos siguen la línea del texto.
            col()
                .role("list")
                .label(t!("Otras opciones"))
                .self_stretch()
                .mx(-12.0)
                .children(otras.iter().map(|r| {
                    let suyo = r.clone();
                    let clave = format!("propuesta-{i}-{}", r.clave());
                    fila(s, l, r, alto, ancho, true)
                        .key(clave.clone())
                        .on_press(move |s: &mut State| s.abrir_ficha_de(&suyo, &clave))
                })),
        )
        .children(leyenda(l, otras.iter()))
}
