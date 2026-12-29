//! Guardar una copia, con lo que va y lo que no, y la vista previa de una antes de traerla.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::idioma::text;
use rune::{El, ScrollSpec, col, row};
use rune_kit::{Button, ButtonVariant, ControlSize};

use super::Lienzo;
use super::dialogos::{Partes, botones, con_salida};
use super::piezas::{DIANA, casilla, dato, estado, peligro, principal};
use crate::copia::que_va::Queda;
use crate::copia::{Parte, Previo, Traer};
use crate::formato;
use crate::icons;
use crate::state::{Dialogo, State};

/// Torrents que se enseñan uno a uno.
const MAXIMO: usize = 100;
/// Apuntes que se enseñan sin pedirlo.
const APUNTES: usize = 40;

fn que_pasara(p: &Previo) -> String {
    if let Some(fallo) = &p.fallo {
        tf!("No se puede traer: {fallo}")
    } else if p.ya_esta {
        t!("Ya lo tienes: no se toca").to_owned()
    } else if p.apartado {
        t!("Ya hay algo distinto con su nombre: irá a una carpeta nueva").to_owned()
    } else if p.hay_archivos {
        t!("Sus archivos ya están: se comprueban, y lo que no coincida se descarga encima")
            .to_owned()
    } else {
        t!("Entra en pausa").to_owned()
    }
}

/// Lo que cabe en un cuadro de estos; lo demás se desplaza.
fn hoja(l: &Lienzo) -> El {
    col()
        .key("copia")
        .w_full()
        .max_h((l.alto - 230.0).max(180.0))
        .scroll(ScrollSpec::default())
        .mask_fade_y(0.0, 0.05)
}

/// Una lista con su título: lo que va, o lo que se queda.
fn lista(l: &Lienzo, titulo: &'static str, que: impl Iterator<Item = El>) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(
            text(titulo)
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .role("heading"),
        )
        .children(que)
}

/// Qué va en la copia, lo que solo va si se pide y qué se queda en este Mac.
pub fn guardar(
    l: &Lienzo,
    con_privados: bool,
    con_adultos: bool,
    con_conversaciones: bool,
) -> Partes {
    let va = Parte::TODAS
        .into_iter()
        .filter(|p| *p != Parte::Conversaciones || con_conversaciones)
        .map(|p| estado(l, &icons::HECHO, p.que_lleva(), l.tk.tinta[1]));
    let no = Queda::TODAS
        .into_iter()
        .map(|q| estado(l, &icons::MENOS, q.dicho(), l.tk.tinta[1]));
    let cuerpo = hoja(l)
        .gap(16.0)
        .child(lista(l, t!("Va en la copia"), va))
        // Lo que hay que decidir, donde se ve sin bajar.
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    casilla(
                        con_conversaciones,
                        t!("Incluir las conversaciones con Undine y lo que recuerda de ti"),
                    )
                    .description(t!("Enteras, con lo que se dijera en ellas"))
                    .on_toggle(|s: &mut State| {
                        if let Some(Dialogo::GuardarCopia {
                            con_conversaciones, ..
                        }) = &mut s.dialogo
                        {
                            *con_conversaciones = !*con_conversaciones;
                        }
                    })
                    .build(&l.k)
                    .min_h(DIANA)
                    .key("con-conversaciones"),
                )
                .child(
                    casilla(con_privados, t!("Incluir los torrents privados"))
                        .description(t!(
                            "Llevan tu clave de cada rastreador: no compartas esta copia."
                        ))
                        .on_toggle(|s: &mut State| {
                            if let Some(Dialogo::GuardarCopia { con_privados, .. }) = &mut s.dialogo
                            {
                                *con_privados = !*con_privados;
                            }
                        })
                        .build(&l.k)
                        .min_h(DIANA)
                        .key("con-privados"),
                )
                .child(
                    casilla(con_adultos, t!("Incluir lo de adultos"))
                        .description(t!(
                            "Si lo incluyes, quien abra la copia verá los nombres y las carpetas"
                        ))
                        .on_toggle(crate::copia::alternar_adultos)
                        .build(&l.k)
                        .min_h(DIANA)
                        .key("con-adultos"),
                ),
        )
        .child(lista(l, t!("Se queda en este Mac"), no));
    let pie = botones(
        l,
        Button::new(t!("Guardar…"))
            .skin(principal(&l.k, &l.tk))
            .on_press(crate::copia::guardar)
            .build(&l.k)
            .key("guardar-copia-ya"),
    );
    (
        t!("Guardar una copia"),
        t!("Para otro Mac, o por si acaso. Quien tenga el archivo puede leerla."),
        cuerpo,
        pie,
    )
}

/// Lo que había antes de traer cada copia: volver a una, o quitar las que se elijan.
pub fn de_antes(s: &State, l: &Lienzo, elegidas: &BTreeSet<PathBuf>) -> Partes {
    let filas = s.copias_de_antes.iter().enumerate().map(|(i, x)| {
        let fecha = formato::fecha_y_hora(x.cuando);
        let (esta, esa) = (x.ruta.clone(), x.ruta.clone());
        row()
            .key(format!("de-antes-{i}"))
            .w_full()
            .gap(8.0)
            .items_center()
            .child(
                casilla(elegidas.contains(&x.ruta), fecha.clone())
                    .description(formato::tamano(x.ocupa))
                    .on_toggle(move |s: &mut State| crate::copia::de_antes::elegir(s, &esta))
                    .build(&l.k)
                    .min_h(DIANA)
                    .grow(1.0)
                    .min_w(0.0)
                    .key(format!("elegir-{i}")),
            )
            .child(
                Button::new(t!("Volver a esta"))
                    .control_size(ControlSize::Small)
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| crate::copia::de_antes::volver(s, &esa))
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!("Volver a la copia del {fecha}")))
                    .key(format!("volver-{i}")),
            )
    });
    let cuantas = elegidas.len();
    let quitar = Button::new(match cuantas {
        0 | 1 => t!("A la Papelera").to_owned(),
        n => tf!("A la Papelera ({n})"),
    })
    .skin(peligro(&l.k))
    .disabled(cuantas == 0)
    .on_press(crate::copia::de_antes::quitar)
    .build(&l.k)
    .key("quitar-de-antes");
    (
        t!("Lo que tenías antes de traer una copia"),
        t!("Se guarda cada vez que traes una. Vuelve a una, o marca las que quieras quitar."),
        hoja(l).gap(6.0).children(filas),
        con_salida(l, t!("Cerrar"), quitar),
    )
}

/// Lo que Undine recordaría de ti si se trae, uno a uno: la copia la ha podido escribir otro, y lo que ponga lo dará por dicho tuyo.
fn recuerdos(l: &Lienzo, t: &Traer) -> Option<El> {
    let p = &t.previsto;
    if p.recuerda.is_empty() || !t.lleva(Parte::Conversaciones) {
        return None;
    }
    let caben = if p.recuerda_entero {
        p.recuerda.len()
    } else {
        APUNTES
    };
    let faltan = p.recuerda.len().saturating_sub(caben);
    let uno = |dice: &String| {
        text(dice.clone())
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .wrap_anywhere()
            .role("listitem")
    };
    let suyos = col()
        .key("recuerdos-de-la-copia")
        .role("list")
        .label(t!("Lo que Undine recordaría de ti"))
        .w_full()
        .gap(4.0)
        .children(p.recuerda.iter().take(caben).map(uno));
    let mas = (faltan > 0).then(|| {
        Button::new(tf!("Ver los {faltan} que faltan"))
            .control_size(ControlSize::Small)
            .variant(ButtonVariant::Ghost)
            .on_press(crate::copia::ver_los_recuerdos)
            .build(&l.k)
            .key("ver-los-recuerdos")
    });
    let caja = col()
        .w_full()
        .gap(6.0)
        .pt(8.0)
        .child(
            casilla(!p.sin_recuerdos, t!("Que Undine recuerde esto de ti"))
                .description(t!(
                    "Lo dará por dicho tuyo. Si la copia no la has hecho tú, léelo antes."
                ))
                .on_toggle(crate::copia::alternar_recuerdos)
                .build(&l.k)
                .min_h(DIANA)
                .key("con-recuerdos"),
        )
        .child(suyos)
        .children(mas);
    Some(caja)
}

/// Qué partes traer, dónde va cada carpeta y qué va a cambiar.
pub fn traer(s: &State, l: &Lienzo, t: &Traer) -> Partes {
    let mut cuerpo = hoja(l).gap(8.0);
    for (i, parte) in Parte::TODAS.into_iter().enumerate() {
        if !t.trae(parte) {
            continue;
        }
        let nombre = match parte {
            Parte::Torrents => format!("{} ({})", parte.nombre(), t.torrents.len()),
            _ => parte.nombre().to_owned(),
        };
        cuerpo = cuerpo.child(
            casilla(t.lleva(parte), nombre)
                .on_toggle(move |s: &mut State| crate::copia::alternar(s, i))
                .build(&l.k)
                .min_h(DIANA)
                .key(format!("parte-{i}")),
        );
    }
    let frase = |texto: String, color| text(texto).font(l.k.ty.text_small).color(color).wrap();
    // A dónde irá cada cosa se decide aquí: va a la vista, antes que lo que solo se lee.
    let de_torrents = t.lleva(Parte::Torrents) || t.lleva(Parte::Ajustes);
    if de_torrents || t.lleva(Parte::Biblioteca) {
        for (i, (vieja, nueva)) in t.carpetas.iter().enumerate() {
            let suya = t.solo_de_la_biblioteca(vieja);
            if !suya && !de_torrents || suya && !t.lleva(Parte::Biblioteca) {
                continue;
            }
            cuerpo = cuerpo.child(
                col()
                    .key(format!("carpeta-{i}"))
                    .w_full()
                    .gap(4.0)
                    .pt(8.0)
                    .child(frase(
                        tf!("En el otro Mac estaban en {}", vieja.display()),
                        l.tk.tinta[1],
                    ))
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .items_center()
                            .child(
                                frase(
                                    match nueva {
                                        Some(n) => tf!("Aquí: {}", n.display()),
                                        None if suya => {
                                            t!("Aquí no está: lo suyo queda guardado").to_owned()
                                        }
                                        None => {
                                            t!("Aquí, sin elegir: irán a tu carpeta de descargas")
                                                .to_owned()
                                        }
                                    },
                                    l.tk.tinta[0],
                                )
                                .grow(1.0)
                                .min_w(0.0),
                            )
                            .child(
                                Button::new(t!("Elegir otra"))
                                    .control_size(ControlSize::Small)
                                    .variant(ButtonVariant::Ghost)
                                    .on_press(move |_: &mut State, tx: &mut rune::Tx| {
                                        crate::copia::emparejar(tx, i);
                                    })
                                    .build(&l.k)
                                    .label(crate::idioma::dicho(tf!(
                                        "Elegir otra carpeta para {}",
                                        vieja.display()
                                    )))
                                    .key(format!("emparejar-{i}")),
                            ),
                    ),
            );
        }
    }
    // Lo que cambia va antes que la lista de torrents, que puede ser larga.
    let cambios = t.cambios(&s.preferencias);
    let ya_esta = cambios.is_empty() && t.torrents.iter().all(|p| p.ya_esta);
    cuerpo = cuerpo.child(
        col()
            .w_full()
            .gap(4.0)
            .pt(8.0)
            .children(
                (ya_esta && t.partes.contains(&true))
                    .then(|| frase(t!("Ya tienes todo lo que trae").to_owned(), l.tk.tinta[0])),
            )
            .children(cambios.into_iter().map(|(c, solo)| {
                // En aviso, lo que después actuará sin que se lo pidan.
                frase(c, if solo { l.tk.warn } else { l.tk.tinta[1] })
            })),
    );
    cuerpo = cuerpo.children(recuerdos(l, t));
    if t.lleva(Parte::Torrents) {
        let ocupan = t.por_bajar();
        if let Some(libre) = crate::sitio::no_cabe(s, Some(ocupan), None) {
            cuerpo = cuerpo.child(frase(
                tf!(
                    "No caben todos: ocupan {} y quedan {}. Entran en pausa, y sigues los que quieras",
                    crate::formato::tamano(ocupan),
                    crate::formato::tamano(libre)
                ),
                l.tk.warn,
            ));
        }
        let lista = &t.torrents;
        for p in lista.iter().take(MAXIMO) {
            let color = if p.fallo.is_some() || p.apartado {
                l.tk.warn
            } else {
                l.tk.tinta[2]
            };
            cuerpo = cuerpo.child(
                col()
                    .w_full()
                    .gap(1.0)
                    .pt(6.0)
                    .child(
                        text(formato::titulo(&p.nombre))
                            .font(l.k.ty.ui)
                            .color(l.tk.tinta[0])
                            .truncate_middle(),
                    )
                    .child(frase(que_pasara(p), color))
                    .children(
                        p.fuera
                            .as_ref()
                            .filter(|_| !p.ya_esta)
                            .map(|d| frase(tf!("En {}", d.display()), l.tk.tinta[1])),
                    ),
            );
        }
        if lista.len() > MAXIMO {
            cuerpo = cuerpo.child(dato(
                l,
                tf!(
                    "y {} más",
                    formato::cantidad((t.torrents.len() - MAXIMO) as u64)
                ),
            ));
        }
    }
    let nada = !t.partes.iter().any(|p| *p);
    let pie = botones(
        l,
        Button::new(t!("Traer"))
            .skin(principal(&l.k, &l.tk))
            .disabled(nada)
            .on_press(crate::copia::aplicar)
            .build(&l.k)
            .key("traer-ya"),
    );
    (
        if t.es_de_antes() {
            t!("Volver a esta copia")
        } else {
            t!("Traer una copia")
        },
        if t.es_de_antes() {
            t!(
                "Vuelven los ajustes de entonces y lo que ya no tengas. Lo que has hecho después se queda."
            )
        } else {
            t!("Antes se guarda lo que tienes ahora. Lo de aquí no se borra.")
        },
        cuerpo,
        pie,
    )
}
