//! La lista: una línea por cosa, para ordenar, comparar y elegir decenas.

use std::borrow::Cow;

use crate::idioma::text;
use rune::{El, GrowthSpec, col, el, icon, row};
use rune_kit::Skeleton;

use super::{
    Filas, casilla, con_gestos, con_la_ola, pega, portada_de, que_se_recorre, se_hojea, suave,
};
use crate::biblioteca::{self, Entrada, Ficha, Orden, Reja};
use crate::formato;
use crate::icons;
use crate::state::State;
use crate::vista::Lienzo;
use crate::vista::piezas::{ancho_panel, margen};
use crate::vista::resultados::DOS_COLUMNAS;

/// Alto de una línea: el mismo con ficha y sin ella.
const LINEA: f32 = 40.0;

/// Lo que ocupa la portada de cada una, o su casilla.
const MINIATURA: [f32; 2] = [28.0, 20.0];

/// Las columnas que caben, de más a menos necesaria.
#[derive(Clone, Copy)]
struct Caben {
    clase: bool,
    formato: bool,
    visto: bool,
    anadido: bool,
}

fn caben(s: &State, l: &Lienzo) -> Caben {
    let ficha = if biblioteca::al_lado::a_la_vista(s) && l.ancho >= DOS_COLUMNAS {
        s.ancho_detalle
    } else {
        0.0
    };
    // Con la letra grande caben menos: cortada, una fecha no dice de qué año es.
    let ancho = (ancho_panel(s, l) - ficha) / l.k.text_scale();
    Caben {
        clase: ancho >= 520.0,
        formato: ancho >= 720.0,
        visto: ancho >= 640.0,
        anadido: ancho >= 800.0,
    }
}

const CLASE: f32 = 88.0;
const FORMATO: f32 = 74.0;
const TAMANO: f32 = 76.0;
const VISTO: f32 = 66.0;
const ANADIDO: f32 = 92.0;

/// Las líneas que van a llegar.
pub(super) fn hueso(l: &Lienzo) -> El {
    let alto = l.k.text_size(LINEA);
    let ancho = l.panel - 2.0 * margen(l);
    let cuantas = (l.alto / alto).ceil().max(1.0) as usize;
    // Ni todas iguales ni al azar: cada nombre mide lo suyo.
    let largo = |i: usize| ancho * [0.34, 0.26, 0.42, 0.3][i % 4];
    let [w, h] = MINIATURA;
    col()
        .w_full()
        .px(margen(l) + 4.0)
        .children((0..cuantas).map(|i| {
            row()
                .w_full()
                .h(alto)
                .gap(10.0)
                .items_center()
                .child(Skeleton::new().width(w).height(h).build(&l.k))
                .child(Skeleton::new().width(largo(i)).height(12.0).build(&l.k))
        }))
}

pub(super) fn lista(s: &State, l: &Lienzo, filas: &Filas) -> El {
    s.biblioteca.por_fila.set(1);
    let caben = caben(s, l);
    let entradas = std::sync::Arc::clone(&s.biblioteca.entradas);
    let claves = std::sync::Arc::clone(&entradas);
    let (lienzo, filas) = (l.clone(), Filas::clone(filas));
    let alto = l.k.text_size(LINEA);
    // Una línea ocupa todo el ancho.
    s.biblioteca.reja.set(Reja {
        mide: [l.panel, alto],
        paso: [l.panel, alto],
    });
    let lineas = col()
        .key("lineas-biblioteca")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            entradas.len(),
            alto,
            move |_: &State, i| Cow::Owned(claves[i].clave.clone()),
            move |s: &State, i| linea(s, &lienzo, &filas, i, &entradas[i], caben, alto),
        );
    col().w_full().h_full().child(cabeceras(s, l, caben)).child(
        el().w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(que_se_recorre(s, l, lineas)),
    )
}

/// Los nombres de las columnas, que también las ordenan.
fn cabeceras(s: &State, l: &Lienzo, caben: Caben) -> El {
    let gustos = &s.preferencias.biblioteca;
    let una = |nombre: &'static str, ancho: Option<f32>, orden: Option<Orden>, al_final: bool| {
        let puesta = orden == Some(gustos.orden) && s.biblioteca.dentro.is_none();
        let mut c = row().h_full().gap(4.0).items_center();
        c = match ancho {
            Some(w) => c.w(l.k.text_size(w)),
            None => c.grow(1.0).min_w(0.0),
        };
        if al_final {
            c = c.justify_end();
        }
        c = c.child(
            text(nombre)
                .font(l.k.ty.text_small_medium)
                .color(if puesta { l.tk.tinta[0] } else { l.tk.tinta[2] })
                .truncate(),
        );
        if puesta {
            // Hacia abajo, de más a menos.
            let vuelta = if gustos.al_reves { -1.0 } else { 1.0 };
            c = c.child(
                icon(&icons::DESPLEGAR, l.dibujo(11.0))
                    .color(l.tk.tinta[1])
                    .rotate(vuelta * std::f32::consts::FRAC_PI_2),
            );
        }
        match orden {
            Some(orden) => c
                .key(format!("columna-{nombre}"))
                .role("button")
                .label(crate::idioma::dicho(tf!(
                    "Ordenar por {}",
                    formato::minuscula(nombre)
                )))
                .on_press(move |s: &mut State| biblioteca::ordenar_por(s, orden)),
            None => c,
        }
    };
    row()
        .key("cabeceras-biblioteca")
        .w_full()
        .h(l.k.text_size(28.0))
        .px(margen(l))
        .child(
            row()
                .w_full()
                .h_full()
                .px(4.0)
                .gap(10.0)
                .items_center()
                .child(el().w(28.0))
                .child(una(t!("Nombre"), None, Some(Orden::Nombre), false))
                .children(
                    caben
                        .clase
                        .then(|| una(t!("Tipo"), Some(CLASE), Some(Orden::Clase), false)),
                )
                .children(
                    caben
                        .formato
                        .then(|| una(t!("Formato"), Some(FORMATO), None, false)),
                )
                .child(una(t!("Tamaño"), Some(TAMANO), Some(Orden::Tamano), true))
                .children(
                    caben
                        .visto
                        .then(|| una(t!("Avance"), Some(VISTO), None, true)),
                )
                .children(
                    caben
                        .anadido
                        .then(|| una(t!("Añadido"), Some(ANADIDO), Some(Orden::Recientes), true)),
                ),
        )
}

fn linea(
    s: &State,
    l: &Lienzo,
    filas: &Filas,
    i: usize,
    e: &Entrada,
    caben: Caben,
    alto: f32,
) -> El {
    let b = &s.biblioteca;
    let elegida = b.elegidas.contains(&e.clave);
    let anterior = i
        .checked_sub(1)
        .is_some_and(|i| b.elegidas.contains(&b.entradas[i].clave));
    let ficha = b.ficha(e.ids[0]);
    let pega = ficha.and_then(|f| pega(s, filas, f));
    let pega = pega.map(|(icono, p)| (icono, p, l.tk.warn)).or_else(|| {
        let sitio = super::en_que_servidor(s, e)?;
        Some((&icons::SERVIDOR, sitio, l.tk.tinta[1]))
    });
    let favorita = b.suyas(e).all(|f| f.e.favorito);
    let dato = |que: String, ancho: f32, al_final: bool| {
        let c = row().w(l.k.text_size(ancho)).child(
            text(que)
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[1])
                .truncate(),
        );
        if al_final { c.justify_end() } else { c }
    };
    let formato_de = if e.junta() {
        e.clase.cuenta(e.ids.len())
    } else {
        ficha.map_or_else(String::new, Ficha::formato)
    };
    let visto = match e.avance {
        Some(a) if a >= 1.0 => ficha.map_or_else(
            || t!("Visto").to_owned(),
            |f| crate::vistos::acabado(f, e.avance),
        ),
        Some(a) => tf!("{:.0} %", a * 100.0),
        None => String::new(),
    };
    let mut dicho = format!("{}, {}", e.titulo, e.clase.uno());
    let mut suma = |que: &str| {
        dicho.push_str(", ");
        dicho.push_str(que);
    };
    suma(&formato_de);
    suma(&formato::tamano(e.tamano));
    // En el orden de su línea y siempre entero, quepa o no en ella: quien lo oye no sabe el ancho, y al abrirse la ficha al lado la
    // misma fila pasaba a llamarse de otra manera. La raya de «sin empezar» no se dice.
    if e.avance.is_some() {
        suma(&visto);
    }
    suma(&formato::fecha(e.anadido));
    if let Some((_, p, _)) = &pega {
        dicho.push_str(&format!(", {p}"));
    }
    if favorita {
        dicho.push_str(t!(", favorito"));
    }
    let nombre = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .items_center()
        .child(
            text(e.titulo.clone())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .children(
            favorita.then(|| icon(&icons::lleno::FAVORITO, l.dibujo(12.0)).color(l.tk.accent)),
        )
        .children(pega.as_ref().map(|(icono, p, tinta)| {
            row()
                .gap(4.0)
                .items_center()
                .child(icon(icono, l.dibujo(13.0)).color(*tinta))
                .child(
                    text(p.clone())
                        .font(l.k.ty.text_small)
                        .color(*tinta)
                        .truncate(),
                )
        }));
    // Mientras se eligen varias, todas llevan su casilla; si no, la portada, y la casilla al señalar.
    let eligiendo = elegida || b.elegidas.len() > 1;
    let suya = (!eligiendo).then(|| {
        el().absolute(0.0, 4.0)
            .inert()
            .a11y_hidden()
            .group_opacity(1.0, 0.0)
            .child(portada_de(s, l, e, pega.is_none(), MINIATURA, 4.0))
    });
    let principio = el()
        .w(28.0)
        .h(28.0)
        .children(suya)
        .child(casilla(l, i, elegida, eligiendo, true));
    let mut fila = row()
        .key(e.clave.clone())
        .w_full()
        .h(alto)
        .px(4.0)
        .gap(10.0)
        .items_center()
        .hover_group()
        .role("option")
        .label(crate::idioma::dicho(dicho))
        .a11y_selected(elegida)
        .radius(l.tk.r_ctl)
        .child(principio)
        .child(nombre)
        .children(
            caben
                .clase
                .then(|| dato(e.clase.uno().to_owned(), CLASE, false)),
        )
        .children(caben.formato.then(|| dato(formato_de, FORMATO, false)))
        .child(dato(formato::tamano(e.tamano), TAMANO, true))
        .children(caben.visto.then(|| dato(visto, VISTO, true)))
        .children(
            caben
                .anadido
                .then(|| dato(formato::fecha(e.anadido), ANADIDO, true)),
        );
    if elegida {
        fila = fila.fill(suave(l));
    } else {
        fila = fila.hover_fill(l.tk.fill[1]);
    }
    if i > 0 && !elegida && !anterior {
        fila = fila.child(
            el().absolute(0.0, 0.0)
                .w_full()
                .pl(36.0)
                .inert()
                .child(el().w_full().h(1.0).fill(l.tk.line[0]).hairline()),
        );
    }
    let fila = con_gestos(fila, i, &e.clave, e.junta());
    let fila = crate::vista::hojear::fila(s, fila, se_hojea(s, e), "lista");
    con_la_ola(s, l, fila, &e.ids, Some(margen(l)))
}
