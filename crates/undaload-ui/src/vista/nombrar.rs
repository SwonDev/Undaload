//! El campo del nombre en el diálogo de añadir.

use crate::idioma::text;
use rune::{El, ScrollSpec, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, Checkbox, ControlSize, TextInput};
use undaload_engines::manager::TorrentMirado;
use undaload_sources::texto::al_derecho;

use super::dialogos::{etiqueta, hueco};
use super::marea::olita;
use super::piezas::{DIANA, dato, estado, letra_grande};
use super::{Lienzo, Turno, por_turnos};
use crate::enlace::Enlace;
use crate::formato;
use crate::icons;
use crate::nombrar::{Nombrar, Renglon};
use crate::paginas::QueHay;
use crate::runtime;
use crate::state::State;

/// Qué trae el torrent y con qué nombre se guarda, si se le puede cambiar.
pub fn partes(s: &State, l: &Lienzo, enlace: Option<&Enlace>) -> Option<El> {
    let n = s.nombrar.as_ref()?;
    let es_pagina = matches!(enlace?, Enlace::Pagina(_));
    let trae = match &n.torrent {
        Some(t) => Some(trae(l, n, t)),
        None if es_pagina => None,
        None => Some(
            row()
                .gap(10.0)
                .items_center()
                .child(olita(l))
                .child(dato(l, t!("Viendo qué trae; puedes descargarlo ya"))),
        ),
    };
    let quieto = s.oceano.quieto.get();
    // De un torrent se mira qué trae; el nombre casi nunca se cambia. Lo que ya se ha cambiado se ve siempre.
    let de_torrent = n.torrent.is_some();
    let nombre = (!de_torrent || n.mas || n.otra_carpeta()).then(|| campo(s, l, n));
    let dentro = (n.mas || n.otros_dentro()).then(|| dentro(l, n, quieto));
    let como_se_llama = col()
        .w_full()
        .gap(10.0)
        .children(nombre.flatten())
        .children(dentro.flatten());
    Some(
        col()
            .w_full()
            .gap(10.0)
            .children(trae)
            .children(archivos(s, l, n, quieto))
            .children(if !de_torrent {
                Some(como_se_llama)
            } else if n.mas || n.cambiado() {
                let suyo = como_se_llama.key("opciones-del-torrent");
                Some(por_turnos(suyo, Turno::Aparta, quieto))
            } else {
                None
            }),
    )
}

/// Lo que hay que saber de una dirección antes de bajarla: que no cifra, y con qué huella se comprobará.
pub fn lo_que_se_comprueba(s: &State, l: &Lienzo) -> Option<El> {
    let p = s.pagina.as_ref()?;
    let huella = p.modo.huella.as_ref().map(|h| {
        estado(
            l,
            &icons::HECHO,
            t!("Al terminar se comprobará que es el original").to_owned(),
            l.tk.ok,
        )
        .help(crate::idioma::dicho(h.clone()))
        .key("con-huella")
    });
    // De una lista de copias, las que no cifran solo están si traen una huella.
    let con_huella = match &p.que {
        Some(Ok(QueHay::SinCifrar)) => Some(p.modo.huella.is_some()),
        Some(Ok(QueHay::Copias(lista))) => crate::paginas::solo_en_claro(lista).then_some(true),
        _ => None,
    };
    let en_claro = con_huella.map(|con_huella| {
        let dicho = crate::paginas::aviso_sin_cifrar(&p.url, con_huella, s.preferencias.privada);
        estado(l, &icons::ALERTA, dicho, l.tk.warn)
            .items_start()
            .key("no-cifra")
    });
    (huella.is_some() || en_claro.is_some())
        .then(|| col().w_full().gap(6.0).children(en_claro).children(huella))
}

/// Lo que trae y, si son varios archivos, cómo elegirlos.
fn trae(l: &Lienzo, n: &Nombrar, t: &TorrentMirado) -> El {
    let tamano = formato::tamano(if n.ninguno { 0 } else { t.tamano_elegido() });
    let mas = Button::new(crate::idioma::dicho(if n.mas {
        t!("Menos opciones")
    } else {
        t!("Más opciones")
    }))
    .control_size(ControlSize::Small)
    .variant(ButtonVariant::Ghost)
    .on_press(crate::nombrar::alternar_mas)
    .build(&l.k)
    .expanded(n.mas)
    .key("mas-opciones");
    if t.archivos < 2 {
        return row()
            .w_full()
            .gap(8.0)
            .items_center()
            .flex_wrap()
            .child(dato(l, tamano).shrink_by(0.0))
            .child(mas);
    }
    let cuantos = formato::cantidad(t.archivos as u64);
    let dicho = match t.elegidos() {
        _ if n.ninguno => tf!("Ninguno de {cuantos} archivos"),
        Some(e) => tf!("{} de {cuantos} archivos · {tamano}", e.len()),
        None => tf!("{cuantos} archivos · {tamano}"),
    };
    let abierto = n.archivos.is_some();
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        // Con la letra grande y en estrecho, el botón va debajo: el total no se corta.
        .flex_wrap()
        .child(
            // Es lo que cambia al marcar: se lee antes que lo que tiene alrededor.
            dato(l, dicho)
                .font(l.k.ty.text_small_medium)
                .color(l.tk.tinta[0])
                .font_features([(*b"tnum", 1)])
                .shrink_by(0.0)
                .key("lo-que-trae")
                .role("status"),
        )
        .child(
            Button::new(crate::idioma::dicho(if abierto {
                t!("Ocultar la lista")
            } else {
                t!("Elegir archivos")
            }))
            .control_size(ControlSize::Small)
            .on_press(crate::nombrar::alternar_archivos)
            .build(&l.k)
            .expanded(abierto)
            .key("elegir-archivos"),
        )
        .child(mas)
}

/// Con más que esto la lista solo monta lo que se ve.
const VIRTUAL: usize = 60;
/// Con menos caben todos a la vista, y no hay nada que filtrar.
const CON_FILTRO: usize = 8;
const FILA: f32 = 34.0;
/// Lo que entra cada carpeta en la de encima.
const SANGRIA: f32 = 24.0;

/// Las casillas de los archivos, con el mismo filtro que en la ficha.
fn archivos(s: &State, l: &Lienzo, n: &Nombrar, quieto: bool) -> Option<El> {
    let escrito = n.archivos.as_ref()?;
    let t = n.torrent.as_ref()?;
    let visibles = crate::nombrar::que_coinciden(n);
    let filtrado = !escrito.text.trim().is_empty();
    let todos = visibles.iter().all(|i| crate::nombrar::se_quiere(n, *i));
    let ninguno = !visibles.iter().any(|i| crate::nombrar::se_quiere(n, *i));
    let cuantos = formato::cantidad(visibles.len() as u64);
    let (ponerlos, quitarlos) = if filtrado {
        (
            tf!("Marcar estos {cuantos}"),
            tf!("Desmarcar estos {cuantos}"),
        )
    } else {
        // Quitarlos todos es como se empieza para quedarse solo con unos pocos.
        (t!("Todos").to_owned(), t!("Ninguno").to_owned())
    };
    let de_una_vez = |nombre: String, si: bool, ya: bool, clave: &'static str| {
        let suyos = visibles.clone();
        Button::new(crate::idioma::dicho(nombre))
            .control_size(ControlSize::Small)
            .disabled(ya)
            .on_press(move |s: &mut State| crate::nombrar::elegir(s, &suyos, si))
            .build(&l.k)
            .key(clave)
    };
    let boton = (!visibles.is_empty()).then(|| {
        row()
            .gap(8.0)
            .flex_wrap()
            .child(de_una_vez(ponerlos, true, todos, "elegir-todos"))
            .child(de_una_vez(quitarlos, false, ninguno, "elegir-ninguno"))
    });
    let alto = l.k.text_size(FILA);
    let caja = col()
        .key("archivos-del-torrent")
        .role("list")
        .label(t!("Archivos"))
        .w_full()
        // Nueve renglones y medio: que se vea que sigue. En una ventana baja, menos.
        .max_h((l.alto * 0.45).clamp(200.0, 9.5 * FILA))
        .scroll(ScrollSpec::default())
        .scroll_margin(16.0)
        // Solo por donde queda algo que ver: si caben todos, el último se ve entero.
        .scroll_edge_fade(16.0);
    let caja = if visibles.is_empty() {
        caja.child(dato(l, t!("Ninguno se llama así")).py(8.0))
    } else {
        let renglones = crate::nombrar::en_arbol(n, &visibles);
        if renglones.len() > VIRTUAL {
            let renglones = std::rc::Rc::new(renglones);
            let (lienzo, claves) = (l.clone(), std::rc::Rc::clone(&renglones));
            caja.child(col().w_full().virtual_rows(
                renglones.len(),
                alto,
                move |_: &State, i| claves[i].clave().into(),
                move |s: &State, i| match &s.nombrar {
                    Some(n) => un_renglon(&lienzo, n, &renglones[i], alto),
                    None => el(),
                },
            ))
        } else {
            caja.children(renglones.iter().map(|r| un_renglon(l, n, r, alto)))
        }
    };
    let filtro = (t.archivos >= CON_FILTRO).then(|| {
        hueco(
            l,
            crate::vista::campo::de_aqui(
                s,
                TextInput::new(escrito)
                    .plain()
                    .label(t!("Filtrar los archivos"))
                    .placeholder(super::piezas::ayuda(t!("Filtrar: temporada 2, srt…")))
                    .width(None)
                    .on_edit_opt(|s: &mut State| s.nombrar.as_mut()?.archivos.as_mut())
                    .build(&l.k),
                "filtro-del-torrent",
                escrito,
                None,
            ),
        )
    });
    Some(por_turnos(
        col()
            .key("archivos-para-elegir")
            .w_full()
            .gap(8.0)
            .children(filtro)
            .children(boton)
            .child(caja),
        Turno::Aparta,
        quieto,
    ))
}

fn un_renglon(l: &Lienzo, n: &Nombrar, renglon: &Renglon, alto: f32) -> El {
    let (hondo, suyo) = match renglon {
        Renglon::Carpeta { hondo, .. } => (*hondo, una_carpeta(l, n, renglon, alto)),
        Renglon::Archivo { indice, hondo } => {
            let quiere = crate::nombrar::se_quiere(n, *indice);
            let suyo = n.torrent.as_ref();
            let suyo = suyo.map_or_else(el, |t| un_archivo(l, t, *indice, quiere, alto));
            (*hondo, suyo)
        }
    };
    // En estrecho, con muchas una dentro de otra, el nombre se quedaría sin sitio.
    let paso = if l.compacto { SANGRIA * 0.6 } else { SANGRIA };
    suyo.pl(l.k.text_size(paso) * hondo.min(5) as f32)
}

/// Una carpeta: se marca entera, dice lo que suma y, pulsada, se recoge.
fn una_carpeta(l: &Lienzo, n: &Nombrar, renglon: &Renglon, alto: f32) -> El {
    let Renglon::Carpeta {
        ruta,
        suyos,
        tamano,
        plegada,
        ..
    } = renglon
    else {
        return el();
    };
    let nombre = al_derecho(&ruta.file_name().unwrap_or_default().to_string_lossy());
    let marcados = suyos
        .iter()
        .filter(|i| crate::nombrar::se_quiere(n, **i))
        .count();
    let todos = marcados == suyos.len();
    let (de_dentro, suya) = (suyos.clone(), ruta.clone());
    let cuantos = match suyos.len() {
        1 => t!("1 archivo").to_owned(),
        n => tf!("{} archivos", formato::cantidad(n as u64)),
    };
    let abre = row()
        .key("plegar")
        .role("button")
        .label(crate::idioma::dicho(nombre.clone()))
        .expanded(!plegada)
        .focusable(true)
        .focus_ring(2.0, 0.0, l.tk.accent)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .gap(6.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .on_press(move |s: &mut State| crate::nombrar::alternar_carpeta(s, &suya))
        .child(
            text(nombre.clone())
                .font(l.k.ty.text_small_medium)
                .color(l.tk.tinta[if marcados > 0 { 0 } else { 2 }])
                .truncate_middle()
                .help_when_truncated(nombre.clone())
                .min_w(0.0),
        )
        .child(
            icon(&icons::DESPLEGAR, 12.0)
                .color(l.tk.tinta[2])
                .shrink_by(0.0)
                .rotate(if *plegada {
                    0.0
                } else {
                    std::f32::consts::FRAC_PI_2
                }),
        );
    row()
        .key(renglon.clave())
        .role("listitem")
        .w_full()
        .h(alto)
        .gap(10.0)
        .items_center()
        .child(
            Checkbox::new(todos)
                .indeterminate(marcados > 0 && !todos)
                .label(crate::idioma::dicho(format!("{nombre}, {cuantos}")))
                .label_with(|_, _| el())
                .on_toggle(move |s: &mut State| crate::nombrar::elegir(s, &de_dentro, !todos))
                .build(&l.k)
                .min_h(DIANA),
        )
        .child(abre)
        .child(
            dato(l, formato::tamano(*tamano))
                .font(l.k.ty.text_small_medium)
                .font_features([(*b"tnum", 1)])
                .shrink_by(0.0),
        )
}

fn un_archivo(l: &Lienzo, t: &TorrentMirado, indice: usize, quiere: bool, alto: f32) -> El {
    let puesto = t.contenido.iter().position(|(i, _)| *i == indice);
    let Some((ruta, tamano)) = puesto.map(|p| (&t.contenido[p].1, t.tamanos[p])) else {
        return el();
    };
    let nombre = al_derecho(&ruta.to_string_lossy());
    // Su carpeta está encima.
    let solo = al_derecho(&ruta.file_name().unwrap_or_default().to_string_lossy());
    row()
        .key(format!("archivo-{indice}"))
        .role("listitem")
        .w_full()
        .h(alto)
        .gap(10.0)
        .items_center()
        .child(
            Checkbox::new(quiere)
                .label(crate::idioma::dicho(nombre.clone()))
                .label_with(|_, _| el())
                .on_toggle(move |s: &mut State| crate::nombrar::elegir(s, &[indice], !quiere))
                .build(&l.k)
                .min_h(DIANA),
        )
        .child(
            text(solo)
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[if quiere { 0 } else { 2 }])
                .truncate_middle()
                .help_when_truncated(nombre)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(dato(l, formato::tamano(tamano)).font_features([(*b"tnum", 1)]))
}

/// Los nombres de dentro, recogidos hasta que se pidan.
fn dentro(l: &Lienzo, n: &Nombrar, quieto: bool) -> Option<El> {
    let torrent = n.torrent.as_ref()?;
    let abrir = Button::new(crate::idioma::dicho(
        if n.dentro.is_some() && l.compacto && letra_grande(l) {
            t!("Dejarlos como vienen")
        } else if n.dentro.is_some() {
            t!("Dejar los nombres de dentro como vienen")
        } else if torrent.contenido.len() == 1 {
            t!("Cambiar el nombre del archivo")
        } else {
            t!("Cambiar los nombres de los archivos")
        },
    ))
    .control_size(ControlSize::Small)
    .on_press(crate::nombrar::alternar_dentro)
    .build(&l.k)
    .key("nombres-de-dentro");
    Some(
        col()
            .w_full()
            .gap(8.0)
            .child(row().child(abrir))
            .children(n.dentro.as_ref().map(|a| {
                let lista = super::nombres::lista(l, a, crate::nombrar::dentro);
                por_turnos(lista.key("los-de-dentro"), Turno::Aparta, quieto)
            })),
    )
}

fn campo(s: &State, l: &Lienzo, n: &Nombrar) -> Option<El> {
    let c = n.campo.as_ref()?;
    let entrada = TextInput::new(&c.texto)
        .plain()
        .label(t!("Nombre"))
        .placeholder(super::piezas::ayuda(&c.original))
        .width(None)
        .on_edit(
            |s: &mut State| match s.nombrar.as_mut().and_then(|n| n.campo.as_mut()) {
                Some(c) => &mut c.texto,
                None => &mut s.consulta,
            },
        )
        .on_submit(|s: &mut State, _: &mut Tx| runtime::anadir(s))
        .build(&l.k)
        .key("nombre-descarga");
    let entrada = if c.extension.is_empty() {
        entrada
    } else {
        row()
            .items_center()
            .gap(2.0)
            .child(entrada.grow(1.0).min_w(0.0))
            .child(
                text(c.extension.clone())
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[2])
                    .nowrap(),
            )
    };
    Some(
        col()
            .key("nombrar")
            .w_full()
            .gap(8.0)
            .child(etiqueta(
                l,
                if n.torrent.is_some() {
                    t!("Nombre de la carpeta")
                } else {
                    t!("Nombre")
                },
            ))
            .child(hueco(l, entrada))
            .children(
                como_queda(s, c.escrito())
                    .map(|dicho| dato(l, dicho).max_lines(0).key("como-queda")),
            ),
    )
}

/// Lo que hay que saber del nombre con el que quedará.
fn como_queda(s: &State, escrito: &str) -> Option<String> {
    let detras = s.pagina.as_ref().map(|p| p.apellido()).unwrap_or_default();
    let entero = format!("{escrito}{detras}");
    let aviso = s
        .queda
        .as_ref()
        .and_then(|_| crate::nombrar::aviso(s, &entero));
    // Que es solo una parte del vídeo se ve también en su nombre.
    aviso.or_else(|| (!detras.is_empty()).then(|| tf!("Se guardará como «{entero}»")))
}
