//! Analizar lo que se quiera: qué, por dónde va, el informe, a su hora y lo que no se mira.

use crate::errores::Sujeto;
use crate::idioma::text;
use rune::{El, LiveRegion, Tx, col, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant};
use undaload_engines::examen::{Encontrado, Informe};

use super::opinion;
use crate::formato;
use crate::icons;
use crate::llegar::examen::{self, Cada, HORAS};
use crate::state::State;
use crate::vista::Lienzo;
use crate::vista::bloques::bloque;
use crate::vista::dialogos::por_dentro;
use crate::vista::dialogos::{Partes, con_salida};
use crate::vista::piezas::Dice as _;
use crate::vista::piezas::{Lado, dato, de_texto, esperando, estado, grupo, peligro, principal};
use crate::vista::tira::{self, Cabida};
use crate::vista::trama::{Agua, tramado};

/// Lo que se enseña de cada lista: el resto está en el informe guardado.
const A_LA_VISTA: usize = 30;

pub(super) fn partes(s: &State, l: &Lienzo) -> Partes {
    let e = &s.llegar.examen;
    if let Some(m) = &e.en_marcha {
        let (mirados, bytes, malos) = m.avance.cuentas();
        let cuerpo = col()
            .w_full()
            .gap(12.0)
            .child(nombre(l, &examen::nombre(&m.que)))
            .child(esperando(
                l,
                &tf!(
                    "{} archivos mirados · {}",
                    formato::cantidad(mirados as u64),
                    formato::tamano(bytes)
                ),
            ))
            .children((malos > 0).then(|| {
                estado(
                    l,
                    &icons::MALWARE,
                    tf!("Con malware, {malos}. Al acabar decides qué hacer"),
                    l.tk.bad,
                )
            }))
            .child(
                dato(
                    l,
                    t!("Puedes cerrar esto y seguir a lo tuyo: usa lo que sobre del Mac. Nada se mueve ni se borra."),
                )
                .max_lines(0),
            );
        let parar = Button::new(t!("Parar"))
            .on_press(examen::parar)
            .disabled(m.avance.parado())
            .build(&l.k)
            .key("parar-analisis");
        return (
            t!("Analizando"),
            "",
            cuerpo,
            con_salida(l, t!("Seguir por detrás"), parar),
        );
    }
    let hay_malos = e.informe().is_some_and(|i| i.cuantos_malos > 0);
    let otro = Button::new(crate::idioma::dicho(if e.informe().is_some() {
        t!("Analizar otra cosa…")
    } else {
        t!("Elegir qué…")
    }));
    let otro = if hay_malos {
        otro.variant(ButtonVariant::Neutral)
    } else {
        otro.skin(principal(&l.k, &l.tk))
    }
    .on_press(examen::elegir)
    .build(&l.k)
    .key("elegir-que-analizar");
    let cuerpo = col()
        .key("analisis")
        .w_full()
        .max_h((l.alto * 0.65).clamp(220.0, 520.0))
        .gap(18.0)
        .scroll(rune::ScrollSpec::default())
        .focusable(true)
        .label(t!("El último análisis y lo que se mira solo"))
        .scroll_edge_fade(20.0)
        .children(e.informe().map(|i| informe(s, l, i)))
        .child(a_su_hora(s, l))
        .child(lo_que_no(s, l));
    (
        t!("Analizar"),
        t!(
            "Un archivo, una carpeta o un disco, haya venido de donde haya venido. Solo se mira: no se aparta nada sin que lo digas."
        ),
        cuerpo,
        con_salida(l, t!("Cerrar"), otro),
    )
}

fn nombre(l: &Lienzo, que: &str) -> El {
    text(que.to_owned())
        .font(l.k.ty.ui_medium)
        .color(l.tk.tinta[0])
        .wrap_anywhere()
        .max_lines(2)
}

fn informe(s: &State, l: &Lienzo, i: &Informe) -> El {
    let (icono, tinta) = if i.cuantos_malos > 0 {
        (&icons::MALWARE, l.tk.bad)
    } else if i.parado || !i.con_antivirus && i.mirados > 0 {
        (&icons::ALERTA, l.tk.warn)
    } else {
        (&icons::HECHO, l.tk.ok)
    };
    let (dia, hora) = (formato::fecha(i.acabo), formato::dia_y_hora(i.acabo).1);
    let mut hoja = col()
        .key("informe")
        .w_full()
        .gap(16.0)
        .live_region(LiveRegion::Polite)
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(nombre(l, &examen::nombre(&i.que)))
                .child(dato(l, format!("{dia}, {hora}"))),
        )
        .child(if std::ptr::eq(icono, &icons::HECHO) {
            limpio(s, l, examen::resumen(i))
        } else {
            estado(l, icono, examen::resumen(i), tinta)
        });
    if !i.malos.is_empty() {
        let malos = i.malos.iter().take(A_LA_VISTA).map(|e| malo(s, l, e));
        hoja = hoja.child(bloque(l, t!("Con malware"), malos));
    }
    if !i.dudosos.is_empty() {
        let dudosos = i.dudosos.iter().take(A_LA_VISTA).map(|e| dudoso(s, l, e));
        hoja = hoja.child(bloque(
            l,
            t!("Raros, sin que conste que sean malos"),
            dudosos,
        ));
    }
    if let Some(lineas) = sin_mirar(l, i) {
        hoja = hoja.child(bloque(l, t!("Lo que no se ha mirado"), [lineas]));
    }
    hoja.child(
        row()
            .gap(8.0)
            .child(
                de_texto(l, t!("Guardar el informe…"), Lado::Izquierdo, |b| {
                    b.on_press(examen::guardar_informe)
                })
                .key("guardar-informe"),
            )
            .child(
                Button::new(t!("Quitar el informe"))
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press(examen::olvidar_informe)
                    .build(&l.k)
                    .key("quitar-informe"),
            ),
    )
}

/// Nada malo: el escudo de la cuarentena, lleno.
fn limpio(s: &State, l: &Lienzo, dicho: String) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(tramado(
            s,
            l,
            &icons::grande::SALUD,
            // Lo que se ve en estrecho: más grande, lo último del cuadro queda debajo del borde.
            36.0,
            l.tk.tinta[0],
            (1.0, Agua::Marea),
            "analisis-limpio",
        ))
        .child(
            text(dicho)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .wrap()
                .min_w(0.0)
                .shrink(),
        )
}

/// Dónde está y por qué se dice de él.
fn ficha(l: &Lienzo, e: &Encontrado) -> El {
    let suyo = examen::nombre(&e.ruta);
    let donde = e.ruta.parent().map(formato::ruta_visible);
    col()
        .w_full()
        .gap(2.0)
        .child(
            text(suyo)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .wrap_anywhere()
                .max_lines(2),
        )
        .children(donde.map(|d| {
            text(formato::partible(&d))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[2])
                .wrap_anywhere()
        }))
        .children((!e.por_que.is_empty()).then(|| {
            text(examen::por_que(e))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .wrap()
        }))
}

fn malo(s: &State, l: &Lienzo, e: &Encontrado) -> El {
    let suyo = examen::nombre(&e.ruta);
    let quitado = s.llegar.examen.quitados.contains(&e.ruta);
    let mandos = if quitado {
        dato(l, t!("En la Papelera"))
    } else {
        let (que, donde) = (e.clone(), e.ruta.clone());
        row()
            .gap(8.0)
            .flex_wrap()
            .child(
                Button::new(t!("A la Papelera"))
                    .skin(peligro(&l.k))
                    .control_size(ControlSize::Small)
                    .disabled(s.llegar.examen.quitando.is_some())
                    .on_press(move |s: &mut State| examen::quitar(s, que.clone()))
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!("Mover {suyo} a la Papelera")))
                    .key(format!("quitar-malo-{}", e.ruta.display())),
            )
            .child(mostrar(l, &suyo, donde))
            .child(opinion::boton(s, l, &e.ruta, Some(&e.sha256)))
    };
    col()
        .key(format!("malo-{}", e.ruta.display()))
        .role("group")
        .label(crate::idioma::dicho(tf!("{suyo}, con malware")))
        .w_full()
        .gap(8.0)
        .py(10.0)
        .child(ficha(l, e))
        .child(mandos)
        .children(opinion::dicha(s, l, &e.ruta))
}

fn dudoso(s: &State, l: &Lienzo, e: &Encontrado) -> El {
    let suyo = examen::nombre(&e.ruta);
    col()
        .key(format!("dudoso-{}", e.ruta.display()))
        .role("group")
        .label(crate::idioma::dicho(tf!("{suyo}, raro")))
        .w_full()
        .gap(6.0)
        .py(10.0)
        .child(ficha(l, e))
        .child(
            row()
                .ml(-12.0)
                .gap(8.0)
                .flex_wrap()
                .child(mostrar(l, &suyo, e.ruta.clone()))
                .child(opinion::boton(s, l, &e.ruta, Some(&e.sha256))),
        )
        .children(opinion::dicha(s, l, &e.ruta))
}

fn mostrar(l: &Lienzo, nombre: &str, ruta: std::path::PathBuf) -> El {
    let clave = format!("mostrar-{}", ruta.display());
    Button::new(t!("Mostrar en el Finder"))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if let Err(e) = tx.reveal_path(&ruta) {
                let dicho = crate::entregar::sin_abrir(&e);
                s.avisar(crate::state::Tono::Mal(Sujeto::archivo(&ruta)), dicho);
            }
        })
        .build(&l.k)
        .label(crate::idioma::dicho(tf!("Mostrar {nombre} en el Finder")))
        .key(clave)
}

/// Lo que no se ha mirado, siempre con su porqué.
fn sin_mirar(l: &Lienzo, i: &Informe) -> Option<El> {
    let otras: Vec<String> = [
        (i.en_nube, t!("solo en iCloud: mirarlos los descargaría")),
        (i.excluidos, t!("que has dicho que no se miren")),
        (i.iguales, t!("que no han cambiado desde la vez anterior")),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, que)| format!("{} {que}", formato::cantidad(n as u64)))
    .collect();
    if i.sin_mirar.is_empty() && otras.is_empty() {
        return None;
    }
    // Uno por motivo: con mil carpetas cerradas, el motivo es el mismo.
    let mut motivos: Vec<(&str, usize, String)> = Vec::new();
    for x in &i.sin_mirar {
        match motivos.iter_mut().find(|(m, ..)| *m == x.por_que) {
            Some((_, n, _)) => *n += 1,
            None => motivos.push((&x.por_que, 1, formato::ruta_visible(&x.ruta))),
        }
    }
    let lineas = motivos.into_iter().map(|(por_que, n, ruta)| {
        let cuales = if n == 1 {
            ruta
        } else {
            tf!("{ruta} y {} más", n - 1)
        };
        format!("{cuales}: {}", crate::idioma::dicho(por_que))
    });
    // Lo que macOS no deja leer se cambia en su sitio, y el botón lleva allí.
    let rincon = i
        .sin_mirar
        .iter()
        .find_map(|x| crate::sistema::Rincon::del_que_habla(&x.por_que));
    Some(
        col()
            .key("sin-mirar")
            .w_full()
            .py(8.0)
            .gap(4.0)
            .children(lineas.chain(otras).map(|t| {
                text(formato::partible(&t))
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .wrap_anywhere()
            }))
            .children(rincon.map(|r| {
                let boton = Button::new(t!("Abrir Ajustes del Sistema"))
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut State| r.abrir(s))
                    .build(&l.k)
                    .key("ajustes-del-mac");
                row().pt(6.0).child(boton)
            })),
    )
}

fn a_su_hora(s: &State, l: &Lienzo) -> El {
    let g = &s.llegar.examen.guardado;
    let sitio = Cabida::Hasta(por_dentro(l));
    let cada = tira::elegir(
        l,
        t!("Cada cuánto se analiza solo"),
        &Cada::TODAS.map(Cada::nombre),
        None,
        Cada::TODAS.iter().position(|c| *c == g.cada),
        sitio,
        |s, i, _| examen::cambiar(s, |g| g.cada = Cada::TODAS[i]),
    )
    .key("cada-cuanto");
    let mut hoja = col()
        .w_full()
        .gap(10.0)
        .child(grupo(l, t!("A su hora")).pt(6.0))
        .child(cada);
    if g.cada != Cada::Nunca {
        let hora = tira::elegir(
            l,
            t!("A qué hora"),
            &HORAS.map(|(_, n)| n),
            None,
            HORAS.iter().position(|(h, _)| *h == g.hora),
            sitio,
            |s, i, _| examen::cambiar(s, |g| g.hora = HORAS[i].0),
        )
        .key("a-que-hora");
        let que = examen::que_programado(s);
        hoja = hoja
            .child(hora)
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .items_center()
                    .child(
                        dato(l, formato::ruta_visible(&que))
                            .truncate()
                            .grow(1.0)
                            .min_w(0.0),
                    )
                    .child(
                        Button::new(t!("Otra carpeta…"))
                            .control_size(ControlSize::Small)
                            .on_press(|_: &mut State, tx: &mut Tx| {
                                crate::runtime::elegir_carpeta(tx, |s, ruta| {
                                    examen::cambiar(s, |g| g.que = ruta);
                                });
                            })
                            .build(&l.k)
                            .label(t!("Elegir otra carpeta que analizar a su hora"))
                            .key("otra-carpeta-que-analizar"),
                    ),
            )
            .child(
                dato(
                    l,
                    t!("Con Undaload abierta, aunque sea en la barra. Si el Mac duerme a esa hora, al despertar. Solo avisa si encuentra algo."),
                )
                .max_lines(0),
            );
    }
    hoja
}

fn lo_que_no(s: &State, l: &Lienzo) -> El {
    let menos = &s.llegar.examen.guardado.menos;
    col()
        .w_full()
        .gap(6.0)
        .child(grupo(l, t!("Lo que no se mira nunca")).pt(6.0))
        .children(menos.iter().enumerate().map(|(i, r)| {
            let nombre = formato::ruta_visible(r);
            row()
                .key(format!("excluida-{i}"))
                .w_full()
                .gap(10.0)
                .items_center()
                .child(icon(&icons::CARPETA, 15.0).color(l.tk.tinta[1]))
                .child(dato(l, nombre.clone()).truncate().grow(1.0).min_w(0.0))
                .child(
                    IconButton::new(&icons::QUITAR)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Small)
                        .dice(tf!("Volver a mirar {nombre}"))
                        .on_press(move |s: &mut State| {
                            examen::cambiar(s, |g| {
                                if i < g.menos.len() {
                                    g.menos.remove(i);
                                }
                            });
                        })
                        .build(&l.k)
                        .key(format!("volver-a-mirar-{i}")),
                )
        }))
        .child(
            row().child(
                de_texto(l, t!("Añadir una carpeta…"), Lado::Izquierdo, |b| {
                    b.on_press(|_: &mut State, tx: &mut Tx| {
                        crate::runtime::elegir_carpeta(tx, examen::excluir);
                    })
                })
                .label(t!("Añadir una carpeta que no se analice"))
                .key("excluir-carpeta"),
            ),
        )
}
