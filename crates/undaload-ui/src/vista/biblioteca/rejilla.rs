//! La rejilla: portadas sin recuadro, con su nombre debajo.

use std::borrow::Cow;

use crate::idioma::text;
use rune::{El, TextStyle, Tx, col, el, icon, row};
use rune_kit::{IconButton, IconButtonVariant, Skeleton};

use super::{
    ARRIBA, Filas, PLACA, abajo, casilla, con_gestos, con_lo_que_dura, pega, placa,
    portada_que_se_hojea, que_se_recorre, raya, resumen, se_hojea,
};
use crate::biblioteca::{Clase, Entrada, Reja, Sitio, acciones, al_lado};
use crate::icons;
use crate::state::State;
use crate::vista::piezas::{Dice as _, ancho_panel, apagada, margen, paso_de_la_ficha};
use crate::vista::recogida::Lista;
use crate::vista::resultados::DOS_COLUMNAS;
use crate::vista::{Lienzo, portadas, tsunami};

const HUECO: f32 = 18.0;
/// Lo que mide como poco una portada.
const MINIMA: f32 = 158.0;

/// Lo que lleva debajo: dos renglones de nombre y uno de datos, que crecen con la letra.
fn pie(l: &Lienzo) -> f32 {
    8.0 + l.k.text_size(56.0)
}

/// ¿Lleva la ficha al lado?
fn hay_ficha(s: &State, l: &Lienzo) -> bool {
    al_lado::a_la_vista(s) && l.ancho >= DOS_COLUMNAS
}

/// Cuántas caben y lo que mide cada una.
pub(super) fn medidas(s: &State, l: &Lienzo) -> (usize, f32, f32) {
    let ficha = if hay_ficha(s, l) {
        s.ancho_detalle + 1.0
    } else {
        0.0
    };
    // Dos puntos de aire: con el redondeo, la última no puede saltar de fila.
    let ancho = ancho_panel(s, l) - ficha - 2.0 * margen(l) - 2.0;
    let minima = if l.compacto { 132.0 } else { MINIMA };
    let caben = (((ancho + HUECO) / (minima + HUECO)).floor() as usize).max(2);
    let casilla = ((ancho - HUECO * (caben - 1) as f32) / caben as f32).floor();
    let proporcion = match s.biblioteca.sitio {
        Sitio::Clase(Clase::Musica) => 1.0,
        Sitio::Clase(Clase::Imagenes | Clase::Videos) => 0.75,
        _ => 1.25,
    };
    (caben, casilla, (casilla * proporcion).round())
}

pub(super) fn rejilla(s: &State, l: &Lienzo, filas: &Filas) -> El {
    let (caben, ancho, alto) = medidas(s, l);
    s.biblioteca.por_fila.set(caben);
    let reja = Reja {
        mide: [ancho, alto + pie(l)],
        paso: [ancho + HUECO, alto + pie(l) + HUECO],
    };
    s.biblioteca.reja.set(reja);
    paso_de_la_ficha(s, hay_ficha(s, l));
    let vuelo = s.recogida.vuelo(&Lista {
        lugar: l.donde.as_ref().map_or("", |(_, lugar)| lugar),
        cuantas: s.biblioteca.entradas.len(),
        caben,
        reja,
        aire: [ARRIBA, abajo(s)],
    });
    let entradas = std::sync::Arc::clone(&s.biblioteca.entradas);
    let claves = std::sync::Arc::clone(&entradas);
    let (lienzo, filas) = (l.clone(), Filas::clone(filas));
    let rejilla = col()
        .key("rejilla")
        .w_full()
        .gaps(HUECO, HUECO)
        .virtual_grid(
            entradas.len(),
            (ancho, alto + pie(l)),
            move |_: &State, i| Cow::Owned(claves[i].clave.clone()),
            move |s: &State, i| {
                let suya = una(s, &lienzo, &filas, i, &entradas[i], [ancho, alto]);
                match &vuelo {
                    Some(vuelo) if !s.tsunami.hay_ola(s.pantalla) => vuelo.lleva(suya, i),
                    _ => suya,
                }
            },
        )
        .virtual_grid_cols(caben);
    que_se_recorre(s, l, rejilla)
}

/// Las portadas que van a llegar, con sus medidas.
pub(super) fn hueso(s: &State, l: &Lienzo) -> El {
    let (caben, ancho, alto) = medidas(s, l);
    let filas = (l.alto / (alto + pie(l) + HUECO)).ceil().max(1.0) as usize;
    let una = || {
        col()
            .w(ancho)
            .h(alto + pie(l))
            .gap(8.0)
            .child(Skeleton::new().width(ancho).height(alto).build(&l.k))
            .child(Skeleton::new().width(ancho * 0.7).height(12.0).build(&l.k))
            .child(Skeleton::new().width(ancho * 0.45).height(9.0).build(&l.k))
    };
    col()
        .w_full()
        .px(margen(l))
        .gap(HUECO)
        .children((0..filas).map(|_| row().gap(HUECO).children((0..caben).map(|_| una()))))
}

/// «Marzo de 2026», si es la primera de su mes: al bajar se sabe por cuándo se va.
fn estrena_mes(b: &crate::biblioteca::Biblioteca, i: usize) -> Option<String> {
    let mes = |i: usize| {
        let f = b.ficha(b.entradas.get(i)?.ids[0])?;
        Some(crate::formato::mes_sin_hora(f.dia()?))
    };
    let suyo = mes(i)?;
    let antes = i.checked_sub(1).and_then(mes);
    (antes.as_ref() != Some(&suyo)).then_some(suyo)
}

/// Qué se hace con las que se ven o suenan; con las demás, dos clics las abren.
fn se_pone(clase: Clase) -> Option<&'static str> {
    match clase {
        Clase::Peliculas | Clase::Series | Clase::Videos => Some(t!("Ver"; "un vídeo")),
        Clase::Musica => Some(t!("Escuchar")),
        _ => None,
    }
}

/// Verla o que suene con un clic, al señalarla.
fn ponerla(l: &Lienzo, e: &Entrada, que: &'static str) -> El {
    let ids = e.ids.clone();
    let mide = portadas::BOTON;
    let boton = IconButton::new(&icons::SEGUIR)
        .variant(IconButtonVariant::Ghost)
        .size_px(mide, mide)
        .dice_corto(que, format!("{que}: {}", e.titulo))
        .on_press(move |s: &mut State, tx: &mut Tx| acciones::abrir(s, &ids, tx))
        .build(&l.k)
        .radius(mide / 2.0)
        .key("poner")
        .hover_group()
        // Tapa el icono del botón: el triángulo es de puntos, como la portada.
        .child(portadas::boton(
            l,
            &e.clase.obra(&e.titulo),
            portadas::Signo::Ver,
        ))
        // Con el teclado y con VoiceOver se abre la propia portada, como con la casilla.
        .focusable(false)
        .a11y_hidden();
    row().group_opacity(0.0, 1.0).child(boton)
}

/// Lo que hacen los botones que salen al señalarla, para quien no la señala: están en el rotor de acciones de VoiceOver.
fn con_sus_acciones(casilla: El, e: &Entrada, favorita: bool, se_puede: bool) -> El {
    let casilla = match se_pone(e.clase).filter(|_| se_puede) {
        Some(que) => {
            let ids = e.ids.clone();
            casilla.a11y_action("poner", que, move |s: &mut State, tx: &mut Tx| {
                acciones::abrir(s, &ids, tx);
            })
        }
        None => casilla,
    };
    let ids = e.ids.clone();
    casilla.a11y_action(
        "gustar",
        a_favoritos(favorita),
        move |s: &mut State, _: &mut Tx| acciones::favorito(s, &ids, !favorita),
    )
}

/// Lo que hace su corazón.
fn a_favoritos(ya: bool) -> &'static str {
    if ya {
        t!("Quitar de Favoritos")
    } else {
        t!("Añadir a Favoritos")
    }
}

/// Lo que mide lo redondo que sale al señalar una portada, y lo que lo separa del borde.
const REDONDO: f32 = portadas::BOTON;
const BORDE: f32 = 8.0;

/// A Favoritos, o fuera de ellos, con un clic al señalarla.
fn gustarla(l: &Lienzo, e: &Entrada, favorita: bool) -> El {
    let ids = e.ids.clone();
    let que = a_favoritos(favorita);
    let (icono, signo) = if favorita {
        (&icons::lleno::FAVORITO, portadas::Signo::CorazonLleno)
    } else {
        (&icons::FAVORITO, portadas::Signo::Corazon)
    };
    let boton = IconButton::new(icono)
        .variant(IconButtonVariant::Ghost)
        .size_px(REDONDO, REDONDO)
        .dice_corto(que, format!("{que}: {}", e.titulo))
        .on_press(move |s: &mut State| acciones::favorito(s, &ids, !favorita))
        .build(&l.k)
        .radius(REDONDO / 2.0)
        .key("gustar")
        .hover_group()
        .child(portadas::boton(l, &e.clase.obra(&e.titulo), signo))
        // Con el teclado y con VoiceOver está en su menú, como lo demás de la portada.
        .focusable(false)
        .a11y_hidden();
    row().group_opacity(0.0, 1.0).child(boton)
}

fn una(s: &State, l: &Lienzo, filas: &Filas, i: usize, e: &Entrada, medidas: [f32; 2]) -> El {
    let b = &s.biblioteca;
    let [ancho, alto] = medidas;
    let radio = l.tk.r_card;
    let elegida = b.elegidas.contains(&e.clave);
    let actual = b.actual == i && !b.elegidas.is_empty();
    let fija = elegida || b.elegidas.len() > 1;
    let a_mano = b.senaladas.tiene(&e.clave);
    let ficha = b.ficha(e.ids[0]);
    let pega = ficha.and_then(|f| pega(s, filas, f));
    let sitio = super::en_que_servidor(s, e);
    let favorita = b.suyas(e).all(|f| f.e.favorito);
    let por_dias = crate::biblioteca::una_a_una(&b.sitio, s.preferencias.biblioteca.orden);
    let mes = por_dias.then(|| estrena_mes(b, i)).flatten();
    // Solo lo que no se lee debajo: el formato va en su segunda línea.
    let arriba = if let Some(mes) = &mes {
        Some(mes.clone())
    } else {
        e.junta()
            .then(|| crate::formato::cantidad(e.ids.len() as u64))
    };
    let mut portada = el()
        .w(ancho)
        .h(alto)
        .radius(radio)
        .child(portada_que_se_hojea(
            s,
            l,
            e,
            pega.is_none(),
            medidas,
            radio,
            "rejilla",
        ))
        .children(arriba.map(|arriba| {
            row()
                .absolute(8.0, 8.0)
                .max_w(ancho - 48.0)
                .inert()
                .a11y_hidden()
                .child(placa(
                    l,
                    &arriba,
                    e.junta().then(|| e.clase.icono()),
                    l.tk.tinta[0],
                ))
        }))
        .children((fija || a_mano).then(|| {
            el().absolute(ancho - 34.0, 4.0)
                .key("sitio-casilla")
                // Al señalarla ya está puesta: que se monte entonces no se nota.
                .mount_whole()
                .child(casilla(l, i, elegida, fija, false))
        }));
    let tapada = s.hojeo.tapa(se_hojea(s, e).as_ref(), "rejilla");
    if let Some(avance) = e.avance.filter(|_| !tapada) {
        portada = portada.child(
            el().absolute(10.0, alto - 12.0)
                .inert()
                .child(raya(l, avance, ancho - 20.0).key("por-donde-iba")),
        );
    }
    if let Some((icono, dicho)) = &pega {
        portada = portada.child(
            row()
                .absolute(8.0, alto - 14.0 - l.k.text_size(PLACA))
                .max_w(ancho - 16.0)
                .inert()
                .a11y_hidden()
                .child(placa(l, dicho, Some(icono), l.tk.warn)),
        );
    } else if let Some(sitio) = &sitio {
        portada = portada.child(
            row()
                .absolute(8.0, alto - 14.0 - l.k.text_size(PLACA))
                .max_w(ancho - 16.0)
                .inert()
                .a11y_hidden()
                .child(placa(l, sitio, Some(&icons::SERVIDOR), l.tk.tinta[0])),
        );
    }
    // Al lado del de ponerla; si abajo va un rótulo, por encima de él.
    let se_pone_aqui = pega.is_none() && se_pone(e.clase).is_some();
    let rotulo = pega.is_some() || sitio.is_some();
    if a_mano {
        let gustarla = gustarla(l, e, favorita)
            .key("sitio-gustar")
            .mount_whole()
            .pin(
                None,
                None,
                Some(if se_pone_aqui {
                    BORDE + REDONDO + 6.0
                } else {
                    BORDE
                }),
                Some(match (rotulo, e.avance.is_some()) {
                    (true, _) => 40.0,
                    (false, true) => 20.0,
                    (false, false) => BORDE,
                }),
            );
        portada = portada.child(gustarla);
    }
    if a_mano
        && pega.is_none()
        && let Some(que) = se_pone(e.clase)
    {
        let ponerla = ponerla(l, e, que).key("sitio-poner").mount_whole().pin(
            None,
            None,
            Some(8.0),
            Some(if e.avance.is_some() { 20.0 } else { 8.0 }),
        );
        portada = portada.child(ponerla);
    }
    // El marco va por fuera de la portada: no le quita sitio ni la mueve.
    let marco = elegida.then(|| {
        el().absolute(-4.0, -4.0)
            .w(ancho + 8.0)
            .h(alto + 8.0)
            .radius(radio + 4.0)
            .inert()
            .border(2.0, l.tk.accent)
    });
    let con_clase = !matches!(b.sitio, Sitio::Clase(_)) && b.dentro.is_none();
    let segunda = match ficha.and_then(|f| f.dia()).filter(|_| por_dias) {
        Some(dia) => crate::formato::fecha_sin_hora(dia),
        None => con_lo_que_dura(s, e, con_clase).unwrap_or_else(|| resumen(b, e, con_clase)),
    };
    let mut dicho = format!("{}, {segunda}", e.titulo);
    if let Some(p) = pega.as_ref().map(|(_, p)| p).or(sitio.as_ref()) {
        dicho.push_str(&format!(", {p}"));
    }
    if let Some(a) = e.avance {
        dicho.push_str(&tf!(", {:.0} % visto", a * 100.0));
    }
    if favorita {
        dicho.push_str(t!(", favorito"));
    }
    let nombre = row()
        .w_full()
        .gap(4.0)
        .children(favorita.then(|| {
            icon(&icons::lleno::FAVORITO, l.dibujo(12.0))
                .color(l.tk.accent)
                .mt(2.0)
        }))
        .child(
            text(e.titulo.clone())
                .font(l.k.text(TextStyle::new(12.5, 600.0).lh(16.0)))
                .color(l.tk.tinta[0])
                // Al final suele ir el año.
                .wrap()
                .max_lines(2)
                .grow(1.0)
                .min_w(0.0),
        );
    let casilla = col()
        .key(e.clave.clone())
        .w(ancho)
        .h(alto + pie(l))
        .gap(8.0)
        .hover_group()
        .on_hover_change({
            let suya = e.clave.clone();
            move |s: &mut State, dentro, tx: &mut Tx| {
                if !dentro || !s.biblioteca.senaladas.entra(&suya) {
                    tx.live_only();
                }
            }
        })
        .role("option")
        .label(crate::idioma::dicho(dicho))
        .a11y_selected(elegida)
        .press_scale(0.985)
        .child(portada.children(marco));
    let casilla = con_sus_acciones(casilla, e, favorita, pega.is_none()).child(
        col().w_full().gap(2.0).inert().child(nombre).child(
            text(segunda)
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[2])
                .truncate(),
        ),
    );
    let casilla = if actual && b.elegidas.len() > 1 {
        casilla.child(
            el().absolute(-7.0, -7.0)
                .w(ancho + 14.0)
                .h(alto + 14.0)
                .radius(radio + 7.0)
                .inert()
                .border(1.0, l.tk.accent.alpha(0.6)),
        )
    } else {
        casilla
    };
    let por_fila = b.por_fila.get().max(1);
    let desde = margen(l) + (i % por_fila) as f32 * (ancho + HUECO);
    let casilla = con_gestos(casilla, i, &e.clave, e.junta());
    let casilla = apagada(casilla, s.yendose.se_van(&e.ids));
    if let Some(suya) = s.tsunami.se_lleva(&e.ids) {
        let claves = e.ids.iter().map(|id| crate::tsunami::de_la_biblioteca(*id));
        let esquina = s.tsunami.esquina(claves);
        return tsunami::arrastrar(s, l, casilla, Some(suya), Some(desde), esquina, false);
    }
    let paso = [ancho + HUECO, alto + pie(l) + HUECO];
    tsunami::desde_donde_estaba(s, casilla, &e.clave, i, por_fila, paso)
}
