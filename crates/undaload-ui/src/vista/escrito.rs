//! Lo que ha escrito otra gente, dentro de una ficha: con sus títulos, sus listas y sus enlaces, y la letra de la app.

use rune::text::{Link, LinkPaint};
use rune::{El, Span, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant};
use undaload_engines::lengua::NoTraduce;
use undaload_engines::taller::lectura::{Bloque, Celda, Clase, Destino, Parrafo, estilo};

use super::Lienzo;
use super::bloques::{con_boton, superficie};
use super::marea::olita;
use super::piezas::{Dice, dato, linea};
use crate::escrito::{self, Leido, Textos, Va};
use crate::icons;
use crate::state::State;

/// En una ficha más estrecha que esto, traducir es solo su dibujo: el sitio es del nombre de quien lo publica.
pub(super) const ESTRECHA: f32 = 420.0;

/// Lo que puede ocupar el nombre del autor en el renglón de arriba: lo que dejan qué es y traducir. El de la fuente, que
/// también va más abajo, cede antes.
pub(super) fn para_el_autor(l: &Lienzo, ancho: f32) -> f32 {
    (ancho - l.k.text_size(125.0)).max(80.0)
}

/// Lo que se lee sin desplegar, en letras.
pub(super) const PLEGADO: usize = 420;

/// Un bloque con su título y lo escrito, plegado si es largo. `desplegar` lo abre y lo recoge.
pub(super) fn bloque(
    l: &Lienzo,
    clave: &str,
    titulo: &str,
    leido: &Leido,
    entero: bool,
    desplegar: impl Fn(&mut State) + 'static,
) -> El {
    let caben = leido.los_que_caben(PLEGADO);
    let sigue = caben < leido.bloques.len();
    let cuantos = if entero { leido.bloques.len() } else { caben };
    let boton = sigue.then(|| {
        Button::new(if entero {
            t!("Leer menos")
        } else {
            t!("Leer más")
        })
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(desplegar)
        .build(&l.k)
        .label(crate::idioma::dicho(format!(
            "{}: {titulo}",
            if entero {
                t!("Leer menos")
            } else {
                t!("Leer más")
            }
        )))
        .key(format!("leer-{clave}"))
    });
    con_boton(
        l,
        titulo,
        None,
        superficie(l)
            .py(12.0)
            .child(cuerpo(l, clave, &leido.bloques[..cuantos])),
    )
    .children(boton.map(|b| row().child(b)))
    .key(format!("escrito-{clave}"))
}

/// Lo escrito, bloque a bloque.
pub(super) fn cuerpo(l: &Lienzo, clave: &str, bloques: &[Bloque]) -> El {
    col()
        .w_full()
        .gap(8.0)
        .children(bloques.iter().enumerate().map(|(i, b)| {
            match b {
                Bloque::Parrafo(p) => parrafo(l, p, i == 0),
                Bloque::Tabla(filas) => tabla(l, filas),
                Bloque::Raya | Bloque::Imagen { .. } | Bloque::Medio(_) => linea(l),
            }
            .key(format!("{clave}-{i}"))
        }))
}

fn parrafo(l: &Lienzo, p: &Parrafo, primero: bool) -> El {
    let (letra, tinta) = match p.clase {
        Clase::Titulo(_) => (l.k.ty.ui_medium, l.tk.tinta[0]),
        Clase::Tal => (l.k.ty.text_small, l.tk.tinta[1]),
        Clase::Cita | Clase::Nota => (l.k.ty.ui, l.tk.tinta[2]),
        _ => (l.k.ty.ui, l.tk.tinta[1]),
    };
    let texto = p.texto.trim_end();
    let dentro = |r: &(u32, u32)| (r.0 as usize) < (r.1 as usize) && r.1 as usize <= texto.len();
    let mut trozos: Vec<Span> = p
        .tramos
        .iter()
        .filter(|t| dentro(&(t.de, t.a)))
        .map(|t| {
            let mut s = Span::new(t.de as usize, t.a as usize);
            if t.estilo & estilo::NEGRITA != 0 {
                s.weight = Some(600.0);
                s.color = Some(l.tk.tinta[0]);
            }
            s.italic = t.estilo & estilo::CURSIVA != 0;
            s.mono = t.estilo & estilo::MONO != 0;
            s
        })
        .collect();
    if p.clase == Clase::Tal {
        trozos = vec![Span::new(0, texto.len()).mono()];
    }
    // Es de fuera: no pasa por las traducciones de la app.
    let mut suyo = rune::text(texto.to_owned())
        .font(letra)
        .color(tinta)
        .w_full()
        .wrap_anywhere()
        .selectable(true);
    let mut webs = Vec::new();
    for e in p.enlaces.iter().filter(|e| dentro(&(e.de, e.a))) {
        let Destino::Fuera(web) = &e.destino else {
            continue;
        };
        let r = e.de as usize..e.a as usize;
        let mut color = Span::new(r.start, r.end);
        color.color = Some(l.tk.accent);
        trozos.push(color);
        suyo = suyo.link(
            Link::new(r, webs.len().to_string())
                .role("link")
                .help(crate::idioma::dicho(web.clone()))
                .hover(LinkPaint::new().underline(l.tk.accent)),
        );
        webs.push(web.clone());
    }
    suyo = suyo.spans(trozos);
    if !webs.is_empty() {
        suyo = suyo.on_link(move |s: &mut State, cual: &str, tx: &mut Tx| {
            if let Some(web) = cual.parse().ok().and_then(|i: usize| webs.get(i)) {
                super::buscar::abrir_web(web.clone())(s, tx);
            }
        });
    }
    match p.clase {
        Clase::Titulo(_) => suyo.role("heading").pt(if primero { 0.0 } else { 6.0 }),
        Clase::Tal => el()
            .w_full()
            .px(10.0)
            .py(8.0)
            .radius(l.tk.r_ctl)
            .fill(l.tk.fill[1])
            .child(suyo),
        Clase::Punto(hondo) => row()
            .w_full()
            .items_start()
            .gap(8.0)
            .pl(f32::from(hondo.min(4)) * 12.0)
            .child(
                rune::text(p.marca.clone().unwrap_or_else(|| "•".to_owned()))
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[2]),
            )
            .child(suyo.min_w(0.0).grow(1.0)),
        _ => suyo,
    }
}

/// Una tabla pequeña, en columnas; una ancha, renglón a renglón, que en una ficha no caben.
fn tabla(l: &Lienzo, filas: &[Vec<Celda>]) -> El {
    const COLUMNAS: usize = 3;
    let anchas = filas.iter().map(Vec::len).max().unwrap_or_default();
    let celda = |c: &Celda| {
        rune::text(c.texto.trim().to_owned())
            .font(if c.cabecera {
                l.k.ty.text_small_medium
            } else {
                l.k.ty.text_small
            })
            .color(l.tk.tinta[if c.cabecera { 0 } else { 1 }])
            .wrap_anywhere()
            .selectable(true)
    };
    let mut caja = col().w_full().gap(6.0);
    for (i, fila) in filas.iter().take(40).enumerate() {
        if i > 0 {
            caja = caja.child(linea(l));
        }
        caja = caja.child(if anchas <= COLUMNAS {
            row().w_full().gap(12.0).items_start().children(
                fila.iter()
                    .map(|c| celda(c).min_w(0.0).grow(1.0).flex_basis(0.0)),
            )
        } else {
            let junto: Vec<&str> = fila
                .iter()
                .map(|c| c.texto.trim())
                .filter(|t| !t.is_empty())
                .collect();
            celda(&Celda {
                texto: junto.join(" · "),
                cabecera: fila.first().is_some_and(|c| c.cabecera),
                ..Celda::default()
            })
        });
    }
    caja
}

/// «Traducir», una vez para toda la ficha: solo si algo está en otro idioma y este Mac sabe hacerlo.
pub(super) fn traducir(
    s: &State,
    l: &Lienzo,
    clave: &str,
    ajena: bool,
    estrecha: bool,
    textos: impl Fn() -> Textos + 'static,
) -> Option<El> {
    let va = escrito::de_la_ficha(s, clave);
    if va.is_none() && !(ajena && crate::lengua::traduce(s)) {
        return None;
    }
    if va.is_some_and(|t| matches!(t.va, Va::Traduciendo)) {
        return Some(
            row()
                .key("traduciendo-la-ficha")
                .h(l.k.text_size(24.0))
                .gap(8.0)
                .items_center()
                .live_region(rune::LiveRegion::Polite)
                .child(olita(l))
                .label(t!("Traduciendo"))
                .children((!estrecha).then(|| dato(l, t!("Traduciendo")))),
        );
    }
    let nombre = match va.map(|t| (&t.va, t.puesta)) {
        Some((Va::Hecha(_), true)) => t!("Ver el original"),
        _ => t!("Traducir"),
    };
    let clave = clave.to_owned();
    if estrecha {
        return Some(
            IconButton::new(&icons::TRADUCIR)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .dice(nombre)
                .on_press(move |s: &mut State| escrito::alternar(s, &clave, textos()))
                .build(&l.k)
                .key("traducir-la-ficha"),
        );
    }
    Some(
        Button::new(nombre)
            .icon(&icons::TRADUCIR)
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut State| escrito::alternar(s, &clave, textos()))
            .build(&l.k)
            .key("traducir-la-ficha"),
    )
}

/// Por qué no se ha podido traducir, y dónde se arregla.
pub(super) fn sin_traducir(s: &State, l: &Lienzo, clave: &str) -> Option<El> {
    let Va::No(no) = &escrito::de_la_ficha(s, clave)?.va else {
        return None;
    };
    let (dice, ajustes) = match no {
        // Aquí no se elige a cuál: se dice y ya está.
        NoTraduce::Igual => (t!("Ya está en tu idioma").to_owned(), false),
        no => crate::lengua::por_que_no(no, &crate::lengua::a_cual(s)),
    };
    Some(
        col()
            .key("sin-traducir")
            .w_full()
            .gap(6.0)
            .live_region(rune::LiveRegion::Polite)
            .child(dato(l, dice).max_lines(0))
            .children(ajustes.then(|| {
                row().child(
                    Button::new(t!("Abrir Ajustes"))
                        .control_size(ControlSize::Small)
                        .on_press(|_: &mut State| {
                            crate::sistema::abrir_idiomas_del_mac();
                        })
                        .build(&l.k)
                        .key("ajustes-de-idioma-de-la-ficha"),
                )
            })),
    )
}
