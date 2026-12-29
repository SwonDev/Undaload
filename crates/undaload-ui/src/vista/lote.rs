//! Los enlaces pegados de una vez, dentro del cuadro de añadir: qué es cada uno, lo que sobra y a dónde van.

use crate::idioma::text;
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, el, icon, row};
use rune_kit::{Button, Checkbox, ControlSize, IconButton, IconButtonVariant};
use undaload_engines::video::Calidad;

use super::Lienzo;
use super::piezas::{DIANA, SOBRA, dato, estado, letra_grande, linea};
use crate::formato;
use crate::icons;
use crate::lote::{self, Linea, Lote, Tipo};
use crate::paginas;
use crate::state::State;
use crate::vista::piezas::Dice as _;
use crate::vista::tira::{self, Cabida};

/// Las que se ofrecen de una vez para todos: caben en una fila.
const CALIDADES: [Calidad; 4] = [
    Calidad::Mejor,
    Calidad::P1080,
    Calidad::P720,
    Calidad::SoloAudio,
];

/// Hasta cuántos enlaces se enseñan de una vez con la letra grande: más, con su propio desplazamiento.
const SIN_TOPE: usize = 12;

pub(super) fn cuerpo(s: &State, l: &Lienzo, lote: &Lote) -> El {
    let van = lote.van();
    let (icono, tinta) = if van == 0 && !lote.falta_alguna() {
        (&icons::ALERTA, l.tk.warn)
    } else {
        (&icons::HECHO, l.tk.ok)
    };
    let titular = match van {
        0 if lote.falta_alguna() => t!("Ninguno elegido").to_owned(),
        0 => t!("Nada nuevo que descargar").to_owned(),
        1 => t!("1 para descargar").to_owned(),
        n => tf!("{n} para descargar"),
    };
    let sin_lo_de_video =
        lote.con_videos() && s.entorno.motores().videos().is_some_and(|v| !v.listo());
    col()
        .key("lote")
        .w_full()
        .gap(10.0)
        .child(
            col()
                .w_full()
                .shrink_by(0.0)
                .gap(2.0)
                .role("status")
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .child(estado(l, icono, titular, tinta).grow(1.0))
                        .children(todas_o_ninguna(l, lote)),
                )
                .children(lote.rangos_dicho().map(|dicho| dato(l, dicho).max_lines(0).pl(24.0)))
                .children(lote.lo_que_no().map(|dicho| dato(l, dicho).pl(24.0)))
                .children((lote.de_mas > 0).then(|| {
                    let dicho = tf!(
                        "Caben {} de una vez. Los otros {} se quedan fuera: pégalos después",
                        crate::enlace::MAX_ENLACES,
                        lote.de_mas
                    );
                    // No vale un `dato`: el suyo se recorta, y con tres renglones solo se pintaba el primero.
                    text(dicho)
                        .font(l.k.ty.text_small)
                        .color(l.tk.warn)
                        .wrap()
                        .pl(24.0)
                })),
        )
        .child(lista(l, lote))
        .children(cortados(l, &lote.cortados))
        .children(lote.sin_cifrar(s.preferencias.privada).map(|dicho| {
            estado(l, &icons::ALERTA, dicho, l.tk.warn)
                .items_start()
                .key("no-cifran")
        }))
        .children(lote.con_videos().then(|| calidad(l, lote)))
        .children(sin_lo_de_video.then(|| {
            dato(
                l,
                tf!(
                    "Si alguno es un vídeo, antes se instalarán las herramientas para descargarlo ({}).",
                    paginas::peso_de_videos(s)
                ),
            )
            .max_lines(0)
        }))
}

/// Con más de uno que elegir, ponerlos o quitarlos todos de una vez. El que no cambiaría nada, apagado.
fn todas_o_ninguna(l: &Lienzo, lote: &Lote) -> Option<El> {
    let hay = lote.lineas.iter().filter(|l| !l.ya).count();
    let boton = |nombre: &'static str, entero: &'static str, si: bool, ya: bool| {
        Button::new(nombre)
            .control_size(ControlSize::Small)
            .disabled(ya)
            .on_press(move |s: &mut State| lote::elegir_todas(s, si))
            .build(&l.k)
            .label(entero)
    };
    (hay > 1).then(|| {
        let ninguno = lote.lineas.iter().all(|l| l.ya || l.quitada);
        row()
            .shrink_by(0.0)
            .gap(8.0)
            .child(
                boton(
                    t!("Todos"),
                    t!("Elegir todos los enlaces"),
                    true,
                    !lote.falta_alguna(),
                )
                .key("todos-los-enlaces"),
            )
            .child(
                boton(t!("Ninguno"), t!("No elegir ningún enlace"), false, ninguno)
                    .key("ningun-enlace"),
            )
    })
}

/// Los que no se pueden bajar porque les falta un trozo, para saber cuáles hay que copiar otra vez.
pub(super) fn cortados(l: &Lienzo, cuales: &[String]) -> Option<El> {
    const A_LA_VISTA: usize = 3;
    let mas = cuales.len().saturating_sub(A_LA_VISTA);
    (!cuales.is_empty()).then(|| {
        col()
            .key("cortados")
            .role("list")
            .label(t!("Enlaces cortados"))
            .w_full()
            .gap(4.0)
            .children(cuales.iter().take(A_LA_VISTA).map(|c| {
                row()
                    .role("listitem")
                    .w_full()
                    .gap(6.0)
                    .items_center()
                    .child(icon(&icons::ALERTA, 14.0).color(l.tk.warn))
                    .child(dato(l, "Cortado:").shrink_by(0.0))
                    .child(
                        dato(l, undaload_engines::credenciales::sin_credenciales(c))
                            .color(l.tk.tinta[1])
                            .truncate_middle(),
                    )
            }))
            .children((mas > 0).then(|| dato(l, tf!("y {mas} más")).pl(20.0)))
    })
}

fn calidad(l: &Lienzo, lote: &Lote) -> El {
    let nombres = CALIDADES.map(|c| match c {
        Calidad::SoloAudio => t!("Audio").into(),
        otra => otra.nombre(),
    });
    let nombres: Vec<&str> = nombres.iter().map(AsRef::as_ref).collect();
    let puesta = CALIDADES.iter().position(|c| *c == lote.calidad);
    let selector = tira::elegir(
        l,
        t!("Calidad de los vídeos"),
        &nombres,
        None,
        puesta,
        if l.compacto {
            Cabida::Todo(super::dialogos::por_dentro(l))
        } else {
            Cabida::Hasta(super::dialogos::por_dentro(l))
        },
        |s, i, _| {
            if let Some(lote) = &mut s.lote {
                lote.calidad = CALIDADES[i];
            }
        },
    )
    .key("calidad-del-lote");
    col()
        .w_full()
        .gap(6.0)
        .child(dato(l, t!("Los vídeos, en")))
        .child(row().w_full().child(selector))
}

fn lista(l: &Lienzo, lote: &Lote) -> El {
    let hay = std::rc::Rc::new(lote.lineas.clone());
    let lienzo = l.clone();
    // En estrecho, lo que lleva y a dónde va no cabe en un renglón, y lo último es a dónde va.
    let alto = l.k.text_size(if l.compacto { 62.0 } else { 48.0 });
    let todas = hay.len() as f32 * alto;
    let caja = col()
        .key("enlaces-pegados")
        .role("list")
        .label(t!("Enlaces pegados"))
        .w_full();
    // Con la letra grande y pocos, se desplaza el cuadro entero y no una cosa dentro de otra.
    let caja = if letra_grande(l) && hay.len() <= SIN_TOPE {
        caja.h(todas)
    } else {
        let tope = if l.alto < 640.0 { 148.0 } else { 244.0 };
        caja.h(todas.min(tope)).scroll(ScrollSpec::default())
    };
    let claves = std::rc::Rc::clone(&hay);
    caja.child(
        col()
            .key("lineas-pegadas")
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                hay.len(),
                alto,
                move |_: &State, i| format!("pegado-{}", claves[i].enlace.texto()).into(),
                move |_: &State, i| una(&lienzo, &hay[i], i, alto),
            ),
    )
}

fn una(l: &Lienzo, e: &Linea, i: usize, alto: f32) -> El {
    let mut detalle = vec![e.tipo.nombre().to_owned()];
    // De lo que se sabe por su nombre qué es, también eso.
    detalle.extend(e.clase.map(|c| c.uno().to_owned()));
    detalle.extend(e.tamano.map(formato::tamano));
    if e.veces > 1 {
        detalle.push(tf!("sale {} veces", e.veces));
    }
    let destino = e.carpeta.as_ref().or(e.por_regla.as_ref());
    if let Some(carpeta) = destino.filter(|_| !e.ya) {
        let nombre = carpeta.file_name().unwrap_or(carpeta.as_os_str());
        let por = if e.carpeta.is_none() {
            t!(", por tu regla")
        } else {
            ""
        };
        detalle.push(tf!("a «{}»{por}", nombre.to_string_lossy()));
    }
    let icono = match (e.tipo, e.clase) {
        (_, Some(clase)) => clase.icono(),
        (Tipo::Pagina, None) => &icons::VIDEO,
        (Tipo::Archivo, None) => &icons::DOCUMENTO,
        (Tipo::Torrent | Tipo::Ed2k, None) => &icons::DESCARGA,
    };
    let apagado = if e.va() { 1.0 } else { 0.5 };
    let marca = if e.ya {
        // Lo que mide la casilla de las demás, con su hueco.
        row()
            .w(28.0)
            .h(16.0)
            .items_center()
            .child(icon(&icons::HECHO, 14.0).color(l.tk.ok))
    } else {
        Checkbox::new(!e.quitada)
            .label(crate::idioma::dicho(tf!("Descargar {}", e.nombre)))
            .label_with(|_, _| el())
            .on_toggle(move |s: &mut State| lote::alternar(s, i))
            .build(&l.k)
            .min_h(DIANA)
            .key("va")
    };
    let aparte = e.va().then(|| {
        let nombre = if e.carpeta.is_some() {
            tf!("Llevar {} con los demás", e.nombre)
        } else {
            tf!("Llevar {} a otra carpeta", e.nombre)
        };
        let puesta = e.carpeta.is_some();
        IconButton::new(if puesta {
            &icons::QUITAR
        } else {
            &icons::CARPETA
        })
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .dice(nombre)
        .on_press(move |s: &mut State, tx: &mut Tx| lote::aparte(s, i, tx))
        .build(&l.k)
        .mx(SOBRA)
        .key("aparte")
    });
    row()
        .key(format!("pegado-{}", e.enlace.texto()))
        .role("listitem")
        .w_full()
        .h(alto)
        .gap(10.0)
        .items_center()
        .children((i > 0).then(|| el().absolute(0.0, 0.0).w_full().inert().child(linea(l))))
        .child(marca)
        .child(
            icon(icono, 16.0)
                .color(l.tk.tinta[1])
                .opacity(apagado)
                .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .opacity(apagado)
                .child(
                    text(e.nombre.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child({
                    let detalle = dato(l, detalle.join(" · "));
                    if l.compacto {
                        detalle.wrap().max_lines(2)
                    } else {
                        detalle.truncate()
                    }
                }),
        )
        .children(e.ya.then(|| dato(l, t!("Ya lo tienes"))))
        .children(aparte)
}
