//! Lo nuevo de una versión, la primera vez que se abre: la ola, el número y tres cosas que probar.
//! Cualquier tecla lo quita de en medio, menos las de bajar si no cabe entero.
//!
//! La primera vez de todas, en lugar del número sale el nombre, y en lugar de las novedades, qué va a pedir
//! macOS y para qué: quien no lo espera dice que no, y luego algo no funciona sin saber por qué.

use crate::idioma::text;
use rune::{Color, El, Key, KeyEvent, ScrollSpec, Shape, TextStyle, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, Switch};

use undaload_actualizar::Novedad;

use super::marco::SE_APAGA;
use super::marea::{cresta, tramar};
use super::ola::{Lugar, ola_viva};
use super::piezas::{VIDRIO, cristal, principal};
use super::{Lienzo, Turno, al_paso, por_turnos};
use crate::al_dia::{self, VERSION};
use crate::state::State;

const ANCHO: f32 = 560.0;
const RELLENO: f32 = 26.0;
/// Lo que se desliza si no cabe.
const LISTA: &str = "lo-del-estreno";
/// Alto de la ola con el número.
const OLA: f32 = 190.0;
/// Lo que mide la ola de la marca, la primera vez.
const ANCHO_DE_LA_OLA: f32 = 150.0;
const LOGO: f32 = 95.0;
/// Lo que queda libre por encima.
const CIELO: f32 = 58.0;
/// Entre la ola y lo que se lee.
const TRAS_LA_OLA: f32 = 20.0;
/// Todo lo demás que no son las novedades: si la ventana es baja, se deslizan ellas.
const ALREDEDOR: f32 = 32.0 + OLA + 24.0 + 32.0 + RELLENO;
/// Lo que ocupa un dibujo.
const DIBUJO: [f32; 2] = [84.0, 58.0];

pub(super) fn pieza(s: &State, l: &Lienzo) -> El {
    let quieto = s.oceano.quieto.get();
    let ancho = (l.ancho - 32.0).min(ANCHO);
    // La primera vez tienen que verse todas sin deslizar en la ventana que sale al abrir, y también en la estrecha, donde la ola
    // ya se ha deshecho antes de llegar a lo que se lee.
    let (tras_la_ola, entre) = match (s.al_dia.primera, l.compacto) {
        (true, true) => (0.0, 6.0),
        (true, false) => (TRAS_LA_OLA, 6.0),
        (false, _) => (TRAS_LA_OLA, 20.0),
    };
    let mut lista = col().w_full().gap(entre);
    let de_mas = if s.al_dia.primera { LOGO } else { 0.0 };
    let (arriba, titulo) = if s.al_dia.primera {
        let cuanto = s.al_dia.del_estreno;
        let [baja, queda] = [cuanto.baja, cuanto.queda].map(crate::formato::a_bulto);
        let entrada = match (al_dia::lo_de_undine(s), cuanto.baja) {
            (None, 0) => {
                t!("Busca, descarga y comparte: en torrents y eD2k se ve tu dirección de Internet. Lo descargado se analiza.").to_owned()
            }
            (None, _) => tf!(
                "Busca, descarga y comparte: en torrents y eD2k se ve tu dirección de Internet. Lo descargado se analiza. Al cerrar esto se descargan el antivirus y más: unos {baja} (ocupan {queda})."
            ),
            (Some(modelo), 0) => {
                let modelo = crate::formato::a_bulto(modelo);
                tf!(
                    "En torrents y eD2k se ve tu dirección de Internet. Lo descargado se analiza. Al cerrar se descarga Undine, la asistente ({modelo}). Mientras, ya puedes usar Undaload."
                )
            }
            (Some(modelo), _) => {
                // Más largo no cabe en la ventana estrecha sin deslizar.
                let modelo = crate::formato::a_bulto(modelo);
                tf!(
                    "En torrents y eD2k se ve tu dirección de Internet. Lo descargado se analiza. Al cerrar se descargan Undine, la asistente ({modelo}), el antivirus y más ({queda}). Ya puedes usar Undaload."
                )
            }
        };
        lista = lista.child(text(entrada).font(l.k.ty.ui).color(l.tk.tinta[0]).wrap());
        for (i, permiso) in permisos(s).into_iter().enumerate() {
            lista = lista.child(renglon(s, l, i, permiso, None));
        }
        (
            nombre(s, l, ancho),
            t!("Undaload, por primera vez").to_owned(),
        )
    } else {
        for (i, n) in al_dia::novedades().iter().enumerate() {
            lista = lista.child(novedad(s, l, i, n));
        }
        let titulo = tf!("Undaload {VERSION}");
        (numero(s, l, ancho, &titulo), tf!("Novedades de {titulo}"))
    };
    let pie = row()
        .w_full()
        .gap(16.0)
        .items_center()
        .justify_end()
        .children((!l.compacto).then(|| {
            text(t!("Cualquier tecla sirve"))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[2])
        }))
        .child(
            Button::new(t!("Seguir"))
                .skin(principal(&l.k, &l.tk))
                .on_press(cerrar)
                .build(&l.k)
                .key("estreno-cerrar"),
        );
    let dentro = col()
        .key("dentro-del-estreno")
        .w_full()
        .max_h(l.alto - 32.0)
        .child(arriba)
        .child(
            col()
                .w_full()
                .min_h(0.0)
                .px(RELLENO)
                .pt(tras_la_ola)
                .pb(RELLENO)
                .gap(24.0)
                .child(
                    // Un par de puntos para la sombra del último botón.
                    lista
                        .key(LISTA)
                        .pb(2.0)
                        .max_h((l.alto - ALREDEDOR - tras_la_ola - de_mas).max(80.0))
                        .scroll(ScrollSpec::default())
                        // Con la letra grande no cabe todo, y sin esto acababa justo al final de un renglón.
                        .scroll_edge_fade(SE_APAGA)
                        .scroll_margin(SE_APAGA)
                        .on_scroll_offset_state(|s: &mut State, p, tx: &mut Tx| {
                            // Lo de la sombra no cuenta.
                            s.al_dia.va_por = (p.max[1] > 2.0).then_some([p.offset[1], p.max[1]]);
                            tx.live_only();
                        }),
                )
                .child(pie),
        );
    let pieza = cristal(l, col().w(ancho))
        .key("dialogo")
        .role("dialog")
        .label(crate::idioma::dicho(titulo))
        .modal(true, cerrar);
    // Como los demás cuadros: si uno da paso a otro, se turnan.
    let hoja = el()
        .key("dentro-del-dialogo")
        .w_full()
        .clip_rounded(VIDRIO)
        .mount_whole()
        .child(por_turnos(dentro, Turno::Releva, quieto));
    al_paso(pieza, quieto).child(al_paso(hoja, quieto))
}

pub(super) fn cerrar(s: &mut State) {
    s.dialogo = None;
    // Al cerrar y no al abrir: así nadie se lleva un sonido sin haber tocado nada.
    if std::mem::take(&mut s.al_dia.primera) {
        crate::sonidos::pedir(s, undaload_voz::Sonido::Empezamos);
    } else if std::mem::take(&mut s.al_dia.estrena) {
        crate::sonidos::pedir(s, undaload_voz::Sonido::AlDia);
    }
    s.al_dia.va_por = None;
}

/// El espacio, antes de que lo coja lo que tenga el foco. «Seguir» lo tiene desde que se abre, sin que se haya ido a él, y lo
/// pulsaría: hasta que no queda nada por leer, desliza. A los de dentro de la lista sí se ha ido, y es suyo.
pub(super) fn espacio(s: &State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let es = matches!(&ev.key, Key::Text(t) if t.as_str() == " ")
        && !(ev.mods.cmd || ev.mods.alt || ev.mods.ctrl);
    let Some([va_por, acaba]) = s.al_dia.va_por.filter(|_| es) else {
        return false;
    };
    let leido = va_por > acaba - 1.0 && !ev.mods.shift;
    if leido || tx.focus_within(LISTA) {
        return false;
    }
    tx.scroll_page(LISTA, if ev.mods.shift { -1 } else { 1 });
    true
}

/// Las teclas con la que está delante: cualquiera la cierra, menos el tabulador y, si no cabe entera, las de deslizar.
pub(super) fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    /// Lo que baja una flecha, como en las listas de Rune.
    const RENGLON: f32 = 40.0;
    if ev.key == Key::Tab {
        return true;
    }
    let sin_atajo = !(ev.mods.cmd || ev.mods.alt || ev.mods.ctrl);
    let Some([va_por, _]) = s.al_dia.va_por.filter(|_| sin_atajo) else {
        cerrar(s);
        return true;
    };
    match &ev.key {
        Key::Down => tx.scroll_to_instant(LISTA, 0.0, va_por + RENGLON),
        Key::Up => tx.scroll_to_instant(LISTA, 0.0, va_por - RENGLON),
        Key::PageDown => tx.scroll_page(LISTA, 1),
        Key::PageUp => tx.scroll_page(LISTA, -1),
        Key::Home => tx.scroll_to_instant(LISTA, 0.0, 0.0),
        Key::End => tx.scroll_to_bottom_instant(LISTA),
        Key::Left | Key::Right => {}
        _ => cerrar(s),
    }
    true
}

/// Unas letras hechas de los mismos puntos que el agua.
fn de_puntos(s: &State, l: &Lienzo, letras: &'static str, cuerpo: f32) -> El {
    tramar(
        &l.tk.puntos,
        &s.oceano,
        el().a11y_hidden().child(
            text(letras)
                .font(TextStyle::new(cuerpo, 800.0))
                .font_features([(*b"tnum", 1)])
                .color(Color::WHITE),
        ),
        2.0,
    )
}

/// El número de la versión, saliendo del agua.
fn numero(s: &State, l: &Lienzo, ancho: f32, titulo: &str) -> El {
    let que = text(t!("Estrenas Undaload"))
        .role("heading")
        .label(crate::idioma::dicho(tf!("Estrenas {titulo}")))
        .font(l.k.text(TextStyle::new(15.0, 600.0)))
        .color(l.tk.tinta[1]);
    en_el_agua(s, l, ancho, OLA, [que, de_puntos(s, l, VERSION, 76.0)])
}

/// La ola de la marca y, saliendo del agua, el nombre.
fn nombre(s: &State, l: &Lienzo, ancho: f32) -> El {
    // En una ventana estrecha, a su tamaño se saldría.
    let letras = de_puntos(s, l, t!("Undaload"), (ancho / 6.2).min(76.0));
    let letras = el().role("heading").label(t!("Undaload")).child(letras);
    en_el_agua(s, l, ancho, OLA + LOGO, [logo(s, l), letras])
}

/// El dibujo de la marca, en puntos y vivo.
fn logo(s: &State, l: &Lienzo) -> El {
    ola_viva(s, l, Lugar::Dialogo, ANCHO_DE_LA_OLA)
}

/// `dentro`, centrado sobre el mar.
fn en_el_agua(s: &State, l: &Lienzo, ancho: f32, alto: f32, dentro: [El; 2]) -> El {
    let cielo = CIELO + alto - OLA;
    el().w_full()
        .h(alto)
        .child(
            // Empieza bajo el título, que se lee sobre liso, y se deshace hacia las novedades.
            el().absolute(0.0, cielo)
                .size(ancho, OLA - CIELO)
                .mask_fade_y(0.0, 0.45)
                .child(cresta(l, &s.oceano, ancho, OLA - CIELO)),
        )
        .child(
            col()
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .pt(26.0)
                .items_center()
                .gap(2.0)
                .children(dentro),
        )
}

fn novedad(s: &State, l: &Lienzo, i: usize, n: &Novedad) -> El {
    if n.probar == "voz" {
        // Se apaga aquí mismo: nadie tiene que ir a buscarlo.
        let puesta = s.preferencias.sonidos || s.preferencias.habla_undine();
        let mando = Switch::new(puesta)
            .flat()
            .track_on_color(l.tk.accent_fill)
            .on_toggle(|s: &mut State| {
                let puesta = s.preferencias.sonidos || s.preferencias.habla_undine();
                crate::sonidos::elegir(s, !puesta);
            })
            .build(&l.k)
            .label(crate::idioma::dicho(t!("Voz y sonidos")))
            .key("novedad-voz");
        return renglon(s, l, i, [&n.dibujo, &n.titulo, &n.texto], Some(mando));
    }
    let probar = al_dia::probar(&n.probar);
    let boton = probar.map(|probar| {
        Button::new(t!("Probar"))
            // Debajo del texto, sin fondo parecería sangrado.
            .variant(if l.compacto {
                ButtonVariant::Neutral
            } else {
                ButtonVariant::Ghost
            })
            .on_press(move |s: &mut State, tx: &mut Tx| {
                cerrar(s);
                probar(s, tx);
            })
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Probar: {}", n.titulo)))
            .key(format!("probar-{i}"))
    });
    renglon(s, l, i, [&n.dibujo, &n.titulo, &n.texto], boton)
}

/// Lo que va a preguntar macOS y para qué lo quiere la app, por el orden en que suele salir.
fn permisos(s: &State) -> Vec<[&'static str; 3]> {
    let mut todos = vec![
        [
            "aviso",
            t!("Avisos"),
            t!("Para decirte que algo ha terminado cuando estés en otra app."),
        ],
        [
            "carpeta",
            t!("Carpeta Descargas"),
            t!("Para guardar ahí lo que descargas, en «Undaload»."),
        ],
        [
            "red",
            t!("Red local"),
            t!("Para enviar vídeo a la tele y que las descargas vayan más rápido."),
        ],
    ];
    if s.al_dia.falta_ed2k {
        todos.push([
            "entrada",
            t!("Conexiones de «amuled»"),
            t!("Es la parte de Undaload que usa eD2k. Sin permiso, va más lento."),
        ]);
    }
    todos
}

/// El dibujo, lo que dice y, si hay, lo que se puede hacer.
fn renglon(
    s: &State,
    l: &Lienzo,
    i: usize,
    [dibujo, titulo, texto]: [&str; 3],
    boton: Option<El>,
) -> El {
    let textos = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(
            text(titulo.to_owned())
                .font(l.k.text(TextStyle::new(15.0, 600.0)))
                .color(l.tk.tinta[0])
                .wrap(),
        )
        .child(
            text(texto.to_owned())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .wrap(),
        );
    let fila = row()
        .key(format!("novedad-{i}"))
        .w_full()
        .gap(18.0)
        .child(dibujar(s, l, dibujo));
    // En estrecho el botón va debajo: al lado dejaría el texto en una tira.
    if l.compacto {
        fila.items_start()
            .child(textos.children(boton.map(|b| row().pt(4.0).child(b))))
    } else {
        fila.items_center().child(textos).children(boton)
    }
}

/// ¿Hay un dibujo con ese nombre?
#[cfg(test)]
pub(crate) fn hay_dibujo(nombre: &str) -> bool {
    !trazos(nombre).is_empty()
}

/// El dibujo de una novedad, en los mismos puntos que la ola.
fn dibujar(s: &State, l: &Lienzo, nombre: &str) -> El {
    let [w, h] = DIBUJO;
    let trazos = trazos(nombre);
    let en = |color: Color| {
        let trazos = trazos.clone();
        el().w(w).h(h).shape_with(move |_, _| {
            trazos.iter().fold(Shape::new(), |forma, t| match t {
                Trazo::Linea(puntos, grosor) => forma.stroke(puntos.clone(), *grosor, color),
                Trazo::Mancha(puntos) => forma.fill(puntos.clone(), color),
            })
        })
    };
    let apagado = Color {
        a: 0.34,
        ..l.tk.puntos[1]
    };
    el().w(w)
        .h(h)
        .a11y_hidden()
        .child(en(apagado))
        .child(tramar(&l.tk.puntos, &s.oceano, en(Color::WHITE), 2.0).absolute(0.0, 0.0))
}

#[derive(Clone)]
enum Trazo {
    Linea(Vec<[f32; 2]>, f32),
    Mancha(Vec<[f32; 2]>),
}

/// Los de cada dibujo, en una caja de 84 por 58; ninguno si no se conoce.
fn trazos(nombre: &str) -> Vec<Trazo> {
    const FINO: f32 = 3.0;
    let caja = |x, y, w, h, r| Trazo::Linea(redondeada(x, y, w, h, r), FINO);
    match nombre {
        // Una ventana que se llena de agua: la versión nueva subiendo dentro de la app.
        "marea" => {
            let agua = |alto: f32, fase: f32| {
                (0..=60).map(move |i| {
                    let x = 10.0 + 64.0 * i as f32 / 60.0;
                    [x, alto + 3.2 * (x / 7.5 + fase).sin()]
                })
            };
            let mut llena: Vec<[f32; 2]> = agua(34.0, 0.0).collect();
            llena.extend([[74.0, 51.0], [10.0, 51.0]]);
            vec![
                caja(6.0, 4.0, 72.0, 50.0, 9.0),
                Trazo::Linea(vec![[6.0, 16.0], [78.0, 16.0]], 2.0),
                Trazo::Linea(agua(25.0, 1.6).collect(), 2.0),
                Trazo::Mancha(llena),
            ]
        }
        // De un portátil a otro.
        // Una gota que suena: ondas que salen de ella.
        "voz" => {
            let onda = |radio: f32| {
                let puntos = (0..=16).map(|i| {
                    let a = std::f32::consts::PI * (i as f32 / 16.0 - 0.5) * 0.62;
                    [26.0 + radio * a.cos(), 31.0 + radio * a.sin()]
                });
                Trazo::Linea(puntos.collect(), FINO)
            };
            let gota = (0..=32).map(|i| {
                let a = std::f32::consts::TAU * i as f32 / 32.0;
                // Redonda por abajo y en punta por arriba.
                let ancho = 11.0 * a.sin() * (a / 2.0).sin().abs();
                [22.0 + ancho, 31.0 - 15.0 * a.cos()]
            });
            vec![
                Trazo::Mancha(gota.collect()),
                onda(20.0),
                onda(31.0),
                onda(42.0),
            ]
        }
        "traslado" => {
            let portatil = |x: f32| {
                [
                    caja(x + 4.0, 24.0, 24.0, 17.0, 3.0),
                    Trazo::Linea(vec![[x, 47.0], [x + 32.0, 47.0]], 4.0),
                ]
            };
            let arco: Vec<[f32; 2]> = (0..=24)
                .map(|i| {
                    let a = std::f32::consts::PI * (1.0 - i as f32 / 24.0);
                    [42.0 + 24.0 * a.cos(), 19.0 - 13.0 * a.sin()]
                })
                .collect();
            let punta = Trazo::Mancha(vec![[59.5, 13.0], [72.5, 13.0], [66.0, 22.0]]);
            let mut todos = vec![Trazo::Linea(arco, FINO), punta];
            todos.extend(portatil(2.0));
            todos.extend(portatil(50.0));
            todos
        }
        // Una campana, con su badajo.
        "aviso" => {
            let cuerpo: Vec<[f32; 2]> = (0..=24)
                .map(|i| {
                    let a = std::f32::consts::PI * (1.0 + i as f32 / 24.0);
                    [42.0 + 14.0 * a.cos(), 22.0 + 14.0 * a.sin()]
                })
                .collect();
            let mut campana = vec![[22.0, 44.0], [28.0, 36.0]];
            campana.extend(cuerpo);
            campana.extend([[56.0, 36.0], [62.0, 44.0], [22.0, 44.0]]);
            vec![
                Trazo::Linea(campana, FINO),
                Trazo::Linea(vec![[42.0, 3.0], [42.0, 8.0]], FINO),
                Trazo::Mancha(redondeada(37.0, 47.0, 10.0, 8.0, 4.0)),
            ]
        }
        // Una carpeta a la que llega algo.
        "carpeta" => vec![
            Trazo::Linea(
                vec![
                    [10.0, 52.0],
                    [10.0, 8.0],
                    [32.0, 8.0],
                    [39.0, 16.0],
                    [74.0, 16.0],
                    [74.0, 52.0],
                    [10.0, 52.0],
                ],
                FINO,
            ),
            Trazo::Linea(vec![[42.0, 23.0], [42.0, 36.0]], FINO),
            Trazo::Mancha(vec![[34.0, 35.0], [50.0, 35.0], [42.0, 45.0]]),
        ],
        // Un router que emite.
        "red" => {
            let onda = |r: f32| {
                let trazo = (0..=16).map(|i| {
                    let a = std::f32::consts::PI * (1.25 + 0.5 * i as f32 / 16.0);
                    [42.0 + r * a.cos(), 32.0 + r * a.sin()]
                });
                Trazo::Linea(trazo.collect(), FINO)
            };
            vec![
                caja(14.0, 36.0, 56.0, 17.0, 6.0),
                Trazo::Mancha(redondeada(22.0, 42.0, 5.0, 5.0, 2.5)),
                Trazo::Mancha(redondeada(31.0, 42.0, 5.0, 5.0, 2.5)),
                onda(12.0),
                onda(20.0),
                onda(28.0),
            ]
        }
        // Una puerta por la que se entra.
        "entrada" => vec![
            Trazo::Linea(
                vec![[44.0, 8.0], [70.0, 8.0], [70.0, 50.0], [44.0, 50.0]],
                FINO,
            ),
            Trazo::Linea(vec![[12.0, 29.0], [45.0, 29.0]], FINO),
            Trazo::Mancha(vec![[43.0, 20.0], [43.0, 38.0], [55.0, 29.0]]),
        ],
        // Las dos teclas del atajo.
        "atajo" => {
            // El lazo de ⌘, de un solo trazo: cada ojal acaba donde empieza el lado que lleva al siguiente.
            let mut lazo = Vec::new();
            for (cx, cy, desde) in [
                (13.5, 20.5, 0.25),
                (13.5, 37.5, 0.0),
                (30.5, 37.5, 0.75),
                (30.5, 20.5, 0.5),
            ] {
                lazo.extend((0..=12).map(|i| {
                    let a = std::f32::consts::TAU * (desde + 0.75 * i as f32 / 12.0);
                    [cx + 4.5 * a.cos(), cy + 4.5 * a.sin()]
                }));
            }
            lazo.push(lazo[0]);
            vec![
                caja(3.0, 10.0, 38.0, 38.0, 9.0),
                caja(45.0, 10.0, 36.0, 38.0, 9.0),
                Trazo::Linea(lazo, 2.0),
                Trazo::Linea(vec![[57.0, 20.0], [57.0, 38.0]], FINO),
                Trazo::Linea(vec![[69.0, 20.0], [58.0, 29.0], [70.0, 38.0]], FINO),
            ]
        }
        _ => Vec::new(),
    }
}

/// Contorno cerrado de una caja con las esquinas redondas.
fn redondeada(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<[f32; 2]> {
    let mut puntos = Vec::new();
    for (cx, cy, cuarto) in [
        (x + w - r, y + r, 3.0),
        (x + w - r, y + h - r, 0.0),
        (x + r, y + h - r, 1.0),
        (x + r, y + r, 2.0),
    ] {
        puntos.extend((0..=8).map(|i| {
            let a = std::f32::consts::FRAC_PI_2 * (cuarto + i as f32 / 8.0);
            [cx + r * a.cos(), cy + r * a.sin()]
        }));
    }
    puntos.push(puntos[0]);
    puntos
}
