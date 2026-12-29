//! Cómo suena: el ecualizador con sus curvas, el volumen igualado y el fundido.

use crate::idioma::text;
use rune::{Align, Drag, El, Phase, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Slider, TextInput};
use undaload_reproductor::{BANDAS, Nivelado, TOPE_BANDA};

use super::super::Lienzo;
use super::super::piezas::cristal;
use super::{boton, ficha};
use crate::formato;
use crate::icons;
use crate::musica::{self, CURVAS, Desplegado};
use crate::state::State;
use crate::vista::tira::{self, Cabida};

/// Lo que mide el panel.
const ANCHO: f32 = 420.0;
/// Lo que mide cada mando de banda.
const ALTO_BANDA: f32 = 112.0;

/// El botón, y su panel si está abierto.
pub(super) fn boton_de_sonido(s: &State, l: &Lienzo, capas: &mut Vec<El>) -> El {
    let abierto = s.musica.desplegado == Some(Desplegado::Sonido);
    if abierto {
        capas.push(panel(s, l));
    }
    boton(&icons::ECUALIZADOR, t!("Ecualizador y volumen igualado"))
        .pressed(abierto)
        .on_press(|s: &mut State| musica::desplegar(s, Desplegado::Sonido))
        .build(&l.k)
        .key("boton-sonido")
}

fn rotulo(l: &Lienzo, que: &str) -> El {
    text(que.to_owned())
        .role("heading")
        .font(l.k.ty.ui_medium)
        .color(l.tk.tinta[0])
}

fn panel(s: &State, l: &Lienzo) -> El {
    let ancho = ANCHO.min(l.ancho - 20.0);
    cristal(l, col().w(ancho).px(18.0).py(16.0).gap(14.0))
        .key("panel-sonido")
        .role("dialog")
        .label(t!("Cómo suena"))
        .anchored(
            "boton-sonido",
            rune::Side::Top,
            Align::End,
            super::encima(l),
        )
        .modal(true, |s: &mut State| s.musica.desplegado = None)
        .child(ecualizador(s, l))
        .child(nivelado(s, l))
        .child(fundido(s, l))
        .children(crate::reproduccion::tecnica::camino(s).map(|c| {
            col()
                .w_full()
                .gap(4.0)
                .child(rotulo(l, t!("Del archivo al altavoz")))
                .child(text(c).font(l.k.ty.text_small).color(l.tk.tinta[1]).wrap())
        }))
}

fn ecualizador(s: &State, l: &Lienzo) -> El {
    let a = &s.preferencias.musica;
    let puesta = musica::curva_puesta(a);
    let mut curvas = row()
        .key("curvas")
        .role("group")
        .label(t!("Curvas"))
        .w_full()
        .gap(6.0)
        .flex_wrap();
    let suyas = a.curvas.keys().map(String::as_str);
    for nombre in CURVAS.iter().map(|(n, _)| *n).chain(suyas) {
        let cual = nombre.to_owned();
        curvas = curvas.child(ficha(
            l,
            nombre,
            puesta == Some(nombre),
            move |s: &mut State| {
                poner_curva(s, &cual);
            },
        ));
    }
    let bandas = row().w_full().justify_between().children(
        BANDAS
            .iter()
            .enumerate()
            .map(|(i, hercios)| banda(l, i, *hercios, a.bandas[i])),
    );
    let mut abajo = row().w_full().gap(8.0).items_center();
    if let Some(campo) = &s.musica.nombre_de_curva {
        abajo = abajo
            .child(
                TextInput::new(campo)
                    .label(t!("Nombre de la curva"))
                    .placeholder(super::super::piezas::ayuda(t!("Cómo se llama")))
                    .width(None)
                    .on_edit(|s: &mut State| s.musica.nombre_de_curva.get_or_insert_default())
                    .on_submit(|s: &mut State, _: &mut Tx| guardar_curva(s))
                    .build(&l.k)
                    .key("nombre-de-curva")
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                Button::new(t!("Guardar"))
                    .on_press(guardar_curva)
                    .build(&l.k)
                    .key("guardar-curva"),
            );
    } else if puesta.is_none() {
        abajo = abajo.child(
            Button::new(t!("Guardar esta curva"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| {
                    s.musica.nombre_de_curva = Some(rune::TextEdit::new(""));
                    s.foco = Some("nombre-de-curva");
                })
                .build(&l.k)
                .key("nueva-curva"),
        );
    } else if let Some(suya) = puesta.filter(|n| a.curvas.contains_key(*n)) {
        let cual = suya.to_owned();
        abajo = abajo.child(
            Button::new(crate::idioma::dicho(tf!("Borrar «{suya}»")))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| {
                    let cual = cual.clone();
                    musica::ajustar(s, true, |a| {
                        a.curvas.remove(&cual);
                    });
                })
                .build(&l.k)
                .key("borrar-curva"),
        );
    }
    col()
        .w_full()
        .gap(12.0)
        .child(rotulo(l, t!("Ecualizador")))
        .child(curvas)
        .child(bandas)
        .child(abajo)
}

fn banda(l: &Lienzo, i: usize, hercios: u32, db: f32) -> El {
    let dicho = if hercios >= 1_000 {
        format!("{}k", hercios / 1_000)
    } else {
        hercios.to_string()
    };
    let escrito = if db.abs() < 0.05 {
        "0".to_owned()
    } else {
        let numero = formato::decimal(f64::from(db.abs()));
        format!("{}{numero}", if db > 0.0 { "+" } else { "−" })
    };
    col()
        .key(format!("banda-{hercios}"))
        .w(34.0)
        .gap(4.0)
        .items_center()
        .child(
            text(escrito)
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(if db.abs() > 0.05 {
                    l.tk.tinta[0]
                } else {
                    l.tk.tinta[1]
                })
                .a11y_hidden(),
        )
        .child(mando(l, i, hercios, db))
        .child(
            text(dicho)
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .a11y_hidden(),
        )
}

/// Un mando de arriba abajo: rune-kit solo los trae tumbados. Se arrastra, y con el teclado va de decibelio en
/// decibelio.
fn mando(l: &Lienzo, i: usize, hercios: u32, db: f32) -> El {
    const TIRADOR: f32 = 14.0;
    let recorrido = ALTO_BANDA - TIRADOR;
    let parte = (db + TOPE_BANDA) / (2.0 * TOPE_BANDA);
    let arriba = (1.0 - parte) * recorrido;
    let centro = ALTO_BANDA / 2.0;
    let (de, alto) = if db >= 0.0 {
        (arriba + TIRADOR / 2.0, centro - arriba - TIRADOR / 2.0)
    } else {
        (centro, arriba + TIRADOR / 2.0 - centro)
    };
    let poner = move |s: &mut State, db: f32, suelta: bool| {
        musica::ajustar(s, suelta, |a| {
            // Cerca del cero se queda en él: es lo que casi siempre se busca.
            a.bandas[i] = if db.abs() < 0.6 { 0.0 } else { db };
        });
    };
    let en = move |y: f32| {
        let parte = 1.0 - ((y - TIRADOR / 2.0) / recorrido).clamp(0.0, 1.0);
        parte * 2.0 * TOPE_BANDA - TOPE_BANDA
    };
    el().key(format!("mando-{hercios}"))
        .role("slider")
        .orientation(rune::Orientation::Vertical)
        .label(crate::idioma::dicho(tf!("{hercios} hercios")))
        .range_value(f64::from(db), f64::from(-TOPE_BANDA), f64::from(TOPE_BANDA))
        .range_step(1.0)
        .a11y_value(tf!("{db:.0} decibelios"))
        .focusable(true)
        .focus_ring(2.0, 1.0, l.tk.accent)
        .radius(8.0)
        .size(28.0, ALTO_BANDA)
        .on_step(move |s: &mut State, pasos, _| poner(s, db + pasos as f32, true))
        .on_set_value(move |s: &mut State, valor, _| poner(s, valor as f32, true))
        .on_double_press(move |s: &mut State| poner(s, 0.0, true))
        .on_drag(
            move |s: &mut State, d: &mut Drag, tx: &mut Tx| match d.phase {
                Phase::Down => {
                    d.data = db;
                    poner(s, en(d.y), false);
                    tx.instant();
                }
                Phase::Move => {
                    poner(s, en(d.y), false);
                    tx.instant();
                }
                Phase::Up => {
                    let fin = if d.cancelled() { d.data } else { en(d.y) };
                    poner(s, fin, true);
                }
            },
        )
        .child(
            el().absolute(12.0, 0.0)
                .size(4.0, ALTO_BANDA)
                .radius(2.0)
                .fill(l.tk.fill[2])
                .inert(),
        )
        .child(
            el().absolute(12.0, de)
                .size(4.0, alto.max(0.0))
                .radius(2.0)
                .fill(l.tk.accent)
                .inert(),
        )
        .child(
            el().absolute(7.0, arriba)
                .size(TIRADOR, TIRADOR)
                .radius(TIRADOR / 2.0)
                .fill(l.tk.tinta[0])
                .shadow(1.0, 3.0, rune::Color::BLACK.alpha(0.35))
                .inert(),
        )
}

fn poner_curva(s: &mut State, nombre: &str) {
    let suya = s.preferencias.musica.curvas.get(nombre).copied();
    let bandas = suya.or_else(|| {
        CURVAS
            .iter()
            .find(|(n, _)| *n == nombre)
            .map(|(_, bandas)| *bandas)
    });
    if let Some(bandas) = bandas {
        s.musica.nombre_de_curva = None;
        musica::ajustar(s, true, |a| a.bandas = bandas);
    }
}

fn guardar_curva(s: &mut State) {
    let Some(campo) = s.musica.nombre_de_curva.take() else {
        return;
    };
    let nombre: String = campo.text.trim().chars().take(40).collect();
    // Las que trae la app no se cambian.
    if nombre.is_empty() || CURVAS.iter().any(|(n, _)| *n == nombre) {
        s.musica.nombre_de_curva = Some(campo);
        return;
    }
    musica::ajustar(s, true, |a| {
        a.curvas.insert(nombre, a.bandas);
    });
}

fn nivelado(s: &State, l: &Lienzo) -> El {
    textos! { const COMO: [(Nivelado, &str); 3] = [
        (Nivelado::No, t!("Como se grabó")),
        (Nivelado::Cancion, t!("Por canción")),
        (Nivelado::Disco, t!("Por disco")),
    ]; }
    let actual = s.preferencias.musica.nivelar;
    let elegido = COMO.iter().position(|(n, _)| *n == actual);
    let trae = musica::ficha_de_lo_que_suena(s)
        .and_then(|c| c.e.as_ref())
        .is_some_and(|e| e.ganancia.cancion.is_some() || e.ganancia.disco.is_some());
    let explica = if actual == Nivelado::No || trae {
        t!(
            "Para que unas canciones no suenen más fuerte que otras, según lo que diga cada archivo."
        )
    } else {
        t!("Lo que suena ahora no dice lo fuerte que es, así que se deja como está.")
    };
    col()
        .w_full()
        .gap(8.0)
        .child(rotulo(l, t!("Volumen igualado")))
        .child(
            tira::elegir(
                l,
                t!("Volumen igualado"),
                &COMO.map(|(_, n)| n),
                None,
                elegido,
                Cabida::Todo(ANCHO.min(l.ancho - 20.0) - 36.0),
                |s, i, _| musica::ajustar(s, true, |a| a.nivelar = COMO[i].0),
            )
            .key("nivelado"),
        )
        .child(
            text(explica)
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .wrap(),
        )
}

fn fundido(s: &State, l: &Lienzo) -> El {
    let cuanto = s.preferencias.musica.fundido;
    let dicho = if cuanto < 0.5 {
        t!("Sin fundir").to_owned()
    } else {
        format!("{cuanto:.0} s")
    };
    col()
        .w_full()
        .gap(6.0)
        .child(
            row()
                .w_full()
                .child(rotulo(l, t!("Fundir una canción con la siguiente")).grow(1.0))
                .child(
                    text(dicho.clone())
                        .font(l.k.ty.ui)
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[1]),
                ),
        )
        .child(
            Slider::new("fundido", cuanto)
                .control_size(ControlSize::Small)
                .range(0.0..=12.0)
                .keyboard_step(1.0)
                .label(t!("Fundido entre canciones"))
                .hide_label()
                .value_text(dicho)
                .on_change(|s: &mut State, valor: f32, suelta| {
                    musica::ajustar(s, suelta, |a| a.fundido = valor.round());
                })
                .build(&l.k)
                .w_full(),
        )
        .child(
            text(t!(
                "Dos seguidas del mismo disco van siempre sin cortes y sin fundir."
            ))
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .wrap(),
        )
        .child(el().h(0.0))
}
