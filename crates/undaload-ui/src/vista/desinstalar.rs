//! El cuadro para quitar un programa o un juego: qué se va, qué se queda y si se lleva también lo suyo.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::idioma::text;
use rune::{El, col, el};
use rune_kit::Button;
use undaload_engines::desinstalar::{Impedimento, Quitado, Revisado};
use undaload_engines::nombre_de;

use super::Lienzo;
use super::dialogos::{Partes, botones, cerrar_y_ya, con_salida, con_tope};
use super::juegos::parrafo;
use super::llegar::apps;
use super::piezas::{DIANA, casilla, dato, esperando, estado, peligro, principal};
use crate::desinstalar::{self, Paso, Quitable, Visto};
use crate::formato;
use crate::icons;
use crate::state::{Dialogo, State};

pub(super) fn partes(
    s: &State,
    l: &Lienzo,
    que: &Quitable,
    elegidos: &BTreeSet<PathBuf>,
    con_datos: bool,
    paso: &Paso,
) -> Partes {
    let juego = matches!(que, Quitable::Juego(_) | Quitable::DeWindows(_));
    match paso {
        Paso::Mirando => (
            if juego {
                t!("Quitar un juego")
            } else {
                t!("Quitar un programa")
            },
            if juego {
                t!("Se mira cuánto ocupa y que no se esté usando.")
            } else {
                t!("Se comprueba que es el que instaló Undaload y qué ha guardado.")
            },
            col()
                .w_full()
                .gap(12.0)
                .child(nombre(l, que))
                .child(esperando(l, t!("Mirando qué hay suyo"))),
            botones(l, None),
        ),
        Paso::Quitando => (
            t!("Quitando"),
            t!("Va a la Papelera."),
            esperando(l, t!("Ya casi está")),
            el(),
        ),
        Paso::Lista(Visto::Programa(visto)) => preguntar(s, l, que, visto, elegidos),
        Paso::Lista(Visto::Juego(ocupa)) => preguntar_juego(l, que, *ocupa),
        Paso::Lista(Visto::DeWindows { ocupa, partidas }) => {
            preguntar_de_windows(l, que, *ocupa, *partidas, con_datos)
        }
        Paso::Hecha(fin) => hecha(l, que, fin),
        Paso::Impedida(motivo) => {
            let otra_vez = (*motivo == Impedimento::Abierto).then(|| {
                let otra_vez = que.clone();
                Button::new(t!("Ya lo he cerrado"))
                    .skin(principal(&l.k, &l.tk))
                    .on_press(move |s: &mut State| desinstalar::preguntar(s, otra_vez.clone()))
                    .build(&l.k)
                    .key("otra-vez")
            });
            (
                t!("No se puede quitar ahora"),
                t!("Todo sigue como estaba."),
                col().w_full().gap(12.0).child(nombre(l, que)).child(estado(
                    l,
                    &icons::ALERTA,
                    desinstalar::explicar(que, motivo),
                    l.tk.warn,
                )),
                con_salida(l, t!("Cerrar"), otra_vez),
            )
        }
    }
}

fn nombre(l: &Lienzo, que: &Quitable) -> El {
    let version = que.version().unwrap_or_default();
    text(format!("{} {version}", que.nombre()).trim().to_owned())
        .font(l.k.ty.ui_medium)
        .color(l.tk.tinta[0])
        .wrap_anywhere()
        .max_lines(2)
}

fn lista(l: &Lienzo, clave: &'static str, filas: impl IntoIterator<Item = (String, String)>) -> El {
    con_tope(l, col().key(clave).w_full(), 180.0)
        .gap(8.0)
        .children(filas.into_iter().map(|(que, donde)| {
            col()
                .w_full()
                .gap(1.0)
                .child(text(que).font(l.k.ty.ui).color(l.tk.tinta[0]).wrap())
                .child(
                    text(formato::partible(&donde))
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[2])
                        .wrap_anywhere(),
                )
        }))
}

/// De un juego se va lo que se sacó de su descarga, y nada más.
fn preguntar_juego(l: &Lienzo, que: &Quitable, ocupa: u64) -> Partes {
    (
        t!("¿Quitar este juego?"),
        t!("Va a la Papelera: hasta que la vacíes, puedes recuperarlo."),
        col()
            .w_full()
            .gap(12.0)
            .child(nombre(l, que))
            .child(dato(l, tf!("Ocupa {}.", formato::tamano(ocupa))))
            .child(parrafo(
                l,
                t!("Se quedan ScummVM, tus partidas guardadas y lo que se descargó: con «Jugar» vuelve a \
                     estar listo."),
            )),
        botones(l, a_la_papelera(l)),
    )
}

/// De uno de Windows se va su disco entero, y dentro están las partidas.
fn preguntar_de_windows(
    l: &Lienzo,
    que: &Quitable,
    ocupa: u64,
    partidas: usize,
    guardar: bool,
) -> Partes {
    let mut cuerpo = col()
        .w_full()
        .gap(12.0)
        .child(nombre(l, que))
        .child(dato(l, tf!("Ocupa {}.", formato::tamano(ocupa))));
    if partidas == 0 {
        cuerpo = cuerpo.child(parrafo(
            l,
            t!("No se ha visto ninguna partida guardada. Si las guarda en un sitio raro, se van con él."),
        ));
    } else {
        cuerpo = cuerpo
            .child(
                casilla(
                    guardar,
                    t!("Guardar antes las partidas en tu carpeta de Juegos"),
                )
                .description(match partidas {
                    1 => t!("1 archivo entre partidas y ajustes").to_owned(),
                    n => tf!("{n} archivos entre partidas y ajustes"),
                })
                .on_toggle(|s: &mut State| {
                    if let Some(Dialogo::Desinstalar { con_datos, .. }) = &mut s.dialogo {
                        *con_datos = !*con_datos;
                    }
                })
                .build(&l.k)
                .min_h(DIANA)
                .key("con-partidas"),
            )
            .children((!guardar).then(|| {
                estado(
                    l,
                    &icons::ALERTA,
                    t!("Sin guardarlas, al vaciar la Papelera se pierden"),
                    l.tk.warn,
                )
            }));
    }
    (
        t!("¿Quitar este juego?"),
        t!("Va a la Papelera: hasta que la vacíes, puedes recuperarlo."),
        cuerpo.child(parrafo(
            l,
            t!("Se quedan Mast y lo que se descargó: con «Jugar» se vuelve a preparar."),
        )),
        botones(l, a_la_papelera(l)),
    )
}

fn a_la_papelera(l: &Lienzo) -> El {
    Button::new(t!("Mover a la Papelera"))
        .skin(peligro(&l.k))
        .on_press(desinstalar::quitar_ya)
        .build(&l.k)
        .key("quitar-programa")
}

/// El mismo cuadro que el de cualquier otra app: lo que se va, cosa a cosa. Aquí lo suyo no va elegido, que quien la
/// puso desde Undaload puede querer volver a instalarla.
fn preguntar(
    s: &State,
    l: &Lienzo,
    que: &Quitable,
    visto: &Revisado,
    elegidos: &BTreeSet<PathBuf>,
) -> Partes {
    let version = que.version().unwrap_or_default();
    let mut cuerpo = con_tope(l, col().key("lo-que-se-va").w_full(), 460.0)
        .gap(12.0)
        .child(apps::cabeza(
            s,
            l,
            que.ruta(),
            format!("{} {version}", que.nombre()).trim(),
            None,
        ));
    if visto.restos.is_empty() {
        cuerpo = cuerpo.child(parrafo(
            l,
            t!("No ha guardado nada con su nombre en este Mac."),
        ));
    } else {
        cuerpo = cuerpo
            .child(dato(l, t!("Marca lo que quieras llevar también a la Papelera:")).max_lines(0))
            .child(apps::lo_suyo(
                s,
                l,
                &visto.restos,
                elegidos,
                desinstalar::alternar,
            ))
            .child(parrafo(
                l,
                if elegidos.is_empty() {
                    t!("Si no los llevas, se quedan donde están: al instalarlo otra vez seguirá como lo dejaste.")
                } else {
                    t!("Si lo vuelves a instalar, empezará de cero en lo que lleves.")
                },
            ));
    }
    if visto.app.identificador == "org.scummvm.app" {
        cuerpo = cuerpo.child(parrafo(
            l,
            t!("Tus juegos se quedan: al darle a «Jugar» se vuelve a instalar."),
        ));
    }
    if !visto.dudosos.is_empty() {
        cuerpo = cuerpo.child(apps::dudosos(s, l, &visto.dudosos));
    }
    (
        t!("¿Quitar esta app?"),
        t!("Va a la Papelera: hasta que la vacíes, puedes recuperarlo todo."),
        cuerpo.child(apps::donde_esta(s, l)),
        botones(l, a_la_papelera(l)),
    )
}

fn hecha(l: &Lienzo, que: &Quitable, fin: &Quitado) -> Partes {
    let rutas = |rutas: &[std::path::PathBuf]| {
        rutas
            .iter()
            .map(|r| (nombre_de(r), formato::ruta_visible(r)))
            .collect::<Vec<_>>()
    };
    let mut cuerpo = col().w_full().gap(12.0).child(estado(
        l,
        &icons::HECHO,
        tf!("{} está en la Papelera", que.nombre()),
        l.tk.ok,
    ));
    if !fin.fallos.is_empty() {
        cuerpo = cuerpo
            .child(estado(
                l,
                &icons::ALERTA,
                t!("macOS no ha dejado mover esto. Puedes hacerlo tú desde el Finder:"),
                l.tk.warn,
            ))
            .child(lista(l, "no-se-ha-podido", rutas(&fin.fallos)));
    }
    if !fin.quedan.is_empty() {
        cuerpo = cuerpo
            .child(dato(l, t!("Se queda en tu Mac:")))
            .child(lista(l, "se-queda", rutas(&fin.quedan)));
    }
    let juego = matches!(que, Quitable::Juego(_) | Quitable::DeWindows(_));
    (
        if juego {
            t!("Juego quitado")
        } else {
            t!("Programa quitado")
        },
        if juego {
            t!("Lo que se descargó sigue en Descargas: desde ahí puedes volver a jugar.")
        } else {
            t!("Lo descargado para instalarlo sigue en Descargas.")
        },
        cuerpo,
        cerrar_y_ya(l),
    )
}
