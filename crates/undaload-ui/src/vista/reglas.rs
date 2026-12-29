//! Las reglas de la persona: la lista en Ajustes y el cuadro en el que se escribe una, que la lee como una frase
//! y la prueba contra lo que ya se ha bajado.

use crate::idioma::text;
use rune::{El, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, TextInput};

use super::Lienzo;
use super::ajustes::Ajuste;
use super::biblioteca::ficha_pulsable;
use super::dialogos::{Partes, botones, etiqueta, hueco, por_dentro};
use super::piezas::{al_borde, ayuda, dato, estado, linea, principal};
use crate::biblioteca::Clase;
use crate::formato;
use crate::icons;
use crate::reglas::{
    self, Borrador, CALIDADES, Cuando, IDIOMAS, POR_EPISODIO, Prueba, Regla, TAMANOS,
};
use crate::state::{Dialogo, State};
use crate::vista::tira::{self, Cabida};

/// Cuántas de las que cambiarían de sitio se nombran.
const NOMBRADAS: usize = 3;

pub(super) fn en_ajustes(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    let todas = &s.preferencias.reglas.todas;
    let (explicacion, mas) = if todas.is_empty() {
        (
            t!("«Los cómics, a Cómics»"),
            t!("Undaload también te lo propone cuando eliges tú una carpeta."),
        )
    } else {
        (
            t!("Lo que elijas a mano manda siempre"),
            t!("Si valen dos, la más concreta: serie, nombre, web, tamaño y tipo."),
        )
    };
    let mut filas = vec![super::ajustes::fila_con_mas(
        s,
        l,
        t!("Reglas"),
        explicacion,
        mas,
        Button::new(t!("Nueva"))
            .on_press(reglas::nueva)
            .build(&l.k)
            .label(t!("Nueva regla"))
            .key("nueva-regla"),
    )];
    filas.extend(
        todas
            .iter()
            .enumerate()
            .map(|(i, r)| Ajuste::nuevo(&format!("regla {}", r.frase()), una(l, r, i))),
    );
    filas
}

fn una(l: &Lienzo, r: &Regla, i: usize) -> El {
    let frase = r.frase();
    let (cambiar, quitar) = (r.clone(), r.clone());
    row()
        .key(format!("regla-{i}"))
        .w_full()
        .min_h(l.k.text_size(52.0))
        .py(8.0)
        .gap(12.0)
        .items_center()
        .child(
            text(frase.clone())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .wrap()
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0),
        )
        .child(
            al_borde(
                Button::new(t!("Cambiar"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| {
                        reglas::abrir(s, cambiar.clone(), Some(cambiar.clone()));
                    })
                    .build(&l.k),
            )
            .label(crate::idioma::dicho(tf!("Cambiar la regla: {frase}")))
            .key("cambiar-regla"),
        )
        .child(
            Button::new(t!("Quitar"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| reglas::quitar(s, &quitar))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Quitar la regla: {frase}")))
                .key("quitar-regla"),
        )
}

pub(super) fn cuadro(l: &Lienzo, b: &Borrador) -> Partes {
    let r = &b.regla;
    let elegida = match r.cuando {
        Cuando::Serie(_) => 0,
        Cuando::Nombre(_) => 1,
        Cuando::Web(_) => 2,
        Cuando::Clase(_) => 3,
        Cuando::MasDe(_) => 4,
    };
    let que = tira::elegir(
        l,
        t!("A qué se aplica"),
        &[
            t!("Una serie"),
            t!("Un nombre"),
            t!("Una web"),
            t!("Un tipo"),
            t!("Lo grande"),
        ],
        None,
        Some(elegida),
        Cabida::Todo(por_dentro(l)),
        |s, i, _| {
            let dicho = match &s.dialogo {
                Some(Dialogo::Regla(b)) => b.texto.text.trim().to_owned(),
                _ => String::new(),
            };
            reglas::cambiar(s, |r| {
                r.cuando = match i {
                    0 => Cuando::Serie(dicho),
                    1 => Cuando::Nombre(dicho),
                    2 => Cuando::Web(dicho),
                    3 => Cuando::Clase(Clase::Comics),
                    _ => Cuando::MasDe(reglas::GRANDE),
                };
            });
        },
    )
    .key("regla-que");
    let cual = match &r.cuando {
        Cuando::Serie(_) | Cuando::Nombre(_) | Cuando::Web(_) => hueco(
            l,
            TextInput::new(&b.texto)
                .plain()
                .label(match &r.cuando {
                    Cuando::Nombre(_) => t!("Palabras que lleva en el nombre"),
                    Cuando::Web(_) => t!("Dirección de la web"),
                    _ => t!("Nombre de la serie"),
                })
                .placeholder(ayuda(match &r.cuando {
                    Cuando::Nombre(_) => t!("factura"),
                    Cuando::Web(_) => "archive.org",
                    _ => "Silo",
                }))
                .width(None)
                .on_edit(|s: &mut State| match &mut s.dialogo {
                    Some(Dialogo::Regla(b)) => &mut b.texto,
                    _ => &mut s.consulta,
                })
                .on_change(|s: &mut State, _: &mut Tx| reglas::al_escribir(s))
                .on_submit(|s: &mut State, _: &mut Tx| reglas::guardar(s))
                .build(&l.k)
                .key("regla-texto"),
        ),
        Cuando::Clase(puesta) => {
            let puesta = *puesta;
            row().w_full().gap(6.0).flex_wrap().children(
                Clase::TODAS
                    .into_iter()
                    .filter(|c| *c != Clase::Otros)
                    .map(move |c| {
                        ficha_pulsable(l, c.titulo(), c == puesta)
                            .key(format!("regla-clase-{}", c.id()))
                            .on_press(move |s: &mut State| {
                                reglas::cambiar(s, |r| r.cuando = Cuando::Clase(c));
                            })
                    }),
            )
        }
        Cuando::MasDe(puesto) => {
            let nombres: Vec<String> = TAMANOS
                .iter()
                .map(|t| tf!("Más de {}", formato::tamano(*t)))
                .collect();
            let nombres: Vec<&str> = nombres.iter().map(String::as_str).collect();
            tira::elegir(
                l,
                t!("Desde qué tamaño"),
                &nombres,
                None,
                TAMANOS.iter().position(|t| t == puesto),
                Cabida::Todo(por_dentro(l)),
                |s, i, _| reglas::cambiar(s, |r| r.cuando = Cuando::MasDe(TAMANOS[i])),
            )
            .key("regla-tamano")
        }
    };
    let destino = row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            dato(l, formato::ruta_visible(&r.carpeta))
                .color(l.tk.tinta[0])
                .grow(1.0)
                .min_w(0.0)
                .truncate_head(),
        )
        .child(
            Button::new(t!("Elegir otra"))
                .on_press(|_: &mut State, tx: &mut Tx| reglas::elegir_carpeta(tx))
                .build(&l.k)
                .label(t!("Elegir otra carpeta para la regla"))
                .key("regla-carpeta"),
        );
    let idioma = matches!(r.cuando, Cuando::Serie(_)).then(|| {
        let puesto = IDIOMAS.iter().position(|i| *i == r.idioma.as_deref());
        let nombres = IDIOMAS.map(|i| match i {
            None => t!("Cualquiera"),
            Some("en") => t!("Inglés"),
            Some(_) => t!("Castellano"),
        });
        col()
            .w_full()
            .gap(10.0)
            .child(etiqueta(l, t!("En qué idioma")))
            .child(
                tira::elegir(
                    l,
                    t!("En qué idioma"),
                    &nombres,
                    None,
                    puesto,
                    Cabida::Todo(por_dentro(l)),
                    |s, i, _| {
                        reglas::cambiar(s, |r| r.idioma = IDIOMAS[i].map(str::to_owned));
                    },
                )
                .key("regla-idioma"),
            )
    });
    let limite = matches!(r.cuando, Cuando::Serie(_)).then(|| {
        let calidades: Vec<String> = CALIDADES
            .iter()
            .map(|c| c.map_or_else(|| t!("La mejor").to_owned(), reglas::calidad_dicha))
            .collect();
        let tamanos: Vec<String> = POR_EPISODIO
            .iter()
            .map(|t| t.map_or_else(|| t!("Todo").to_owned(), formato::tamano))
            .collect();
        let calidades: Vec<&str> = calidades.iter().map(String::as_str).collect();
        let tamanos: Vec<&str> = tamanos.iter().map(String::as_str).collect();
        let puesta = CALIDADES.iter().position(|c| *c == r.limite.lineas);
        let puesto = POR_EPISODIO.iter().position(|t| *t == r.limite.bytes);
        col()
            .w_full()
            .gap(10.0)
            .child(etiqueta(l, t!("Cada episodio, como mucho")))
            .child(
                tira::elegir(
                    l,
                    t!("Calidad máxima"),
                    &calidades,
                    None,
                    puesta,
                    Cabida::Todo(por_dentro(l)),
                    |s, i, _| {
                        reglas::cambiar(s, |r| r.limite.lineas = CALIDADES[i]);
                    },
                )
                .key("regla-calidad"),
            )
            .child(
                tira::elegir(
                    l,
                    t!("Tamaño máximo de un episodio"),
                    &tamanos,
                    // Escrito no cabe: son cinco en una tira.
                    Some((0, t!("Sin límite"))),
                    puesto,
                    Cabida::Todo(por_dentro(l)),
                    |s, i, _| {
                        reglas::cambiar(s, |r| r.limite.bytes = POR_EPISODIO[i]);
                    },
                )
                .key("regla-tope"),
            )
    });
    let vacia = matches!(
        &r.cuando,
        Cuando::Serie(t) | Cuando::Web(t) | Cuando::Nombre(t) if t.trim().is_empty()
    );
    // La frase es la regla: se lee entera antes de aceptarla.
    let frase = (!vacia).then(|| {
        col()
            .key("regla-leida")
            .w_full()
            .gap(6.0)
            .pt(4.0)
            .role("status")
            .child(linea(l).mb(8.0))
            .child(
                text(format!("{}.", r.frase()))
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[0])
                    .wrap(),
            )
            .child(
                dato(
                    l,
                    match r.cuando {
                        // De lo que ya se tiene no consta de qué web vino.
                        Cuando::Web(_) => {
                            t!("Vale para lo que venga de ella: su página o el servidor del que se descarga.")
                                .to_owned()
                        }
                        _ => lo_que_dice(&b.prueba),
                    },
                )
                .max_lines(0),
            )
    });
    let cuerpo = col()
        .w_full()
        .gap(12.0)
        .child(que)
        .child(cual)
        .child(etiqueta(l, t!("Se guarda en")))
        .child(destino)
        .children(idioma)
        .children(limite)
        .children(frase)
        .children(
            b.fallo
                .as_ref()
                .map(|f| estado(l, &icons::ALERTA, f.clone(), l.tk.warn)),
        )
        .child(el());
    let pie = botones(
        l,
        Button::new(t!("Siempre así"))
            .skin(principal(&l.k, &l.tk))
            .disabled(vacia)
            .on_press(reglas::guardar)
            .build(&l.k)
            .key("guardar-regla"),
    );
    (
        t!("Siempre así"),
        t!("Vale para lo que descargues desde ahora. Lo que ya tienes se queda donde está."),
        cuerpo,
        pie,
    )
}

/// Lo que habría hecho la regla con lo que ya se ha bajado.
fn lo_que_dice(p: &Prueba) -> String {
    let mut partes = Vec::new();
    if !p.irian.is_empty() {
        let mas = p.irian.len().saturating_sub(NOMBRADAS);
        let mut nombres: Vec<String> = p
            .irian
            .iter()
            .take(NOMBRADAS)
            .map(|n| tf!("«{n}»"))
            .collect();
        if mas > 0 {
            nombres.push(tf!("{mas} más"));
        }
        let lista = match nombres.split_last() {
            Some((ultimo, [])) => ultimo.clone(),
            Some((ultimo, resto)) => tf!("{} y {ultimo}", resto.join(", ")),
            None => String::new(),
        };
        partes.push(tf!("De lo que ya has descargado, habrían ido ahí {lista}."));
    }
    match p.en_su_sitio {
        0 => {}
        1 => partes.push(t!("1 ya está en esa carpeta.").to_owned()),
        n => partes.push(tf!("{n} ya están en esa carpeta.")),
    }
    match p.de_otra {
        0 => {}
        1 => partes.push(t!("A 1 le tocaría otra regla más concreta.").to_owned()),
        n => partes.push(tf!("A {n} les tocaría otra regla más concreta.")),
    }
    if partes.is_empty() {
        return t!("De lo que ya has descargado, no le tocaría a nada.").to_owned();
    }
    partes.join(" ")
}
