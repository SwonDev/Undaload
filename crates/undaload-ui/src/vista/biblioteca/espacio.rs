//! Hacer sitio: qué se puede quitar y cuánto se recupera, qué ocupa más y qué está repetido.

use crate::idioma::text;
use rune::{El, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, Checkbox, ControlSize};
use undaload_engines::biblioteca::duplicados::Iguales;

use super::ficha_pulsable;
use crate::biblioteca::despejar::{self, Candidata, Cuales, Para};
use crate::biblioteca::repetidos::{self, Paso};
use crate::biblioteca::{self, Clase, Sitio, acciones};
use crate::formato;
use crate::icons;
use crate::state::State;
use crate::vista::Lienzo;
use crate::vista::marea::tramar;
use crate::vista::piezas::{ANCHO_AJUSTES, DIANA, cuerpo, dato, linea, margen, principal};

/// Grupos de repetidos que se enseñan de una vez: detrás va lo que menos libera.
const GRUPOS: usize = 100;

/// Las que se enseñan antes de pedir más.
const PRIMERAS: usize = 8;

pub(super) fn espacio(s: &State, l: &Lienzo) -> El {
    let hojas = cuerpo(l, "espacio").child(
        col()
            .w_full()
            .max_w(ANCHO_AJUSTES)
            .gap(32.0)
            .pt(4.0)
            .child(hacer_sitio(s, l))
            .child(por_clases(s, l))
            .child(los_repetidos(s, l))
            .child(crate::vista::llegar::apps::en_espacio(l)),
    );
    col()
        .w_full()
        .h_full()
        .child(el().w_full().grow(1.0).min_h(0.0).child(hojas))
        .children(lo_elegido(s, l))
}

/// Lo que se podría quitar, para elegirlo. Lo primero de la pantalla: a eso se viene.
fn hacer_sitio(s: &State, l: &Lienzo) -> El {
    let d = &s.biblioteca.despejar;
    let libre = s
        .disco
        .map(|(libre, _)| tf!("{} libres", formato::tamano(libre)));
    let caja = col()
        .key("hacer-sitio-aqui")
        .w_full()
        .gap(12.0)
        .child(encabezado(l, t!("Hacer sitio"), libre))
        .children(d.para.as_ref().map(|p| para(s, l, p)))
        .children(la_papelera(s, l));
    if d.lista.is_empty() {
        let dicho = if d.sucia || !s.biblioteca.cargada {
            t!("Mirando qué ocupa más")
        } else {
            t!(
                "Aquí no hay nada grande que quitar: lo que ocupa está fuera de tu Biblioteca o son muchos archivos pequeños. Puedes elegir otra carpeta u otro disco en Ajustes."
            )
        };
        return caja.child(dato(l, dicho).max_lines(0));
    }
    let fichas =
        row()
            .w_full()
            .gap(6.0)
            .flex_wrap()
            .children(Cuales::TODOS.into_iter().filter_map(|c| {
                let (n, bytes) = despejar::cuenta(&d.lista, c);
                let nombre = match c {
                    Cuales::Todo => c.nombre().to_owned(),
                    _ if n == 0 => return None,
                    _ => format!("{} · {}", c.nombre(), formato::tamano(bytes)),
                };
                Some(
                    ficha_pulsable(l, &nombre, d.cuales == c)
                        .key(format!("cuales-{c:?}"))
                        .on_press(move |s: &mut State| {
                            s.biblioteca.despejar.cuales = c;
                            s.biblioteca.despejar.desplegada = false;
                        }),
                )
            }));
    let vistas = despejar::a_la_vista(s);
    let caben = if d.desplegada { vistas.len() } else { PRIMERAS };
    let mas = vistas.len().saturating_sub(caben);
    let todas = vistas
        .iter()
        .all(|c| c.ids.iter().all(|id| d.elegidas.contains(id)));
    // Elegir de golpe lo que más ocupa sería tirarlo casi todo: solo con lo que ya tiene un porqué.
    let de_golpe = (d.cuales != Cuales::Todo).then(|| {
        Button::new(crate::idioma::dicho(if todas {
            t!("No elegir ninguna")
        } else {
            t!("Elegirlas todas")
        }))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(despejar::alternar_todas)
        .build(&l.k)
        .key("elegir-todas")
    });
    caja.child(fichas)
        .child(
            col()
                .key("candidatas")
                .role("list")
                .label(t!("Lo que se puede quitar"))
                .w_full()
                .children(
                    vistas
                        .iter()
                        .take(caben)
                        .enumerate()
                        .map(|(i, c)| candidata(s, l, c, i)),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .children((mas > 0).then(|| {
                    Button::new(crate::idioma::dicho(tf!("Ver {mas} más")))
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut State| s.biblioteca.despejar.desplegada = true)
                        .build(&l.k)
                        .key("ver-mas-candidatas")
                }))
                .children(de_golpe),
        )
}

/// Lo que esperaba a que hubiera sitio, y cuánto falta.
fn para(s: &State, l: &Lienzo, p: &Para) -> El {
    let titulo = crate::obra::titulo(&p.titulo);
    let falta = p.no_cabe(s).map(|libre| p.tamano.saturating_sub(libre));
    let dicho = match falta {
        // Lo elegido ya basta: se dice antes de tirarlo, para no tirar de más.
        Some(falta) if despejar::en_su_disco(s, p).is_some_and(|r| r >= falta) => {
            tf!("Con lo elegido ya cabe «{titulo}»")
        }
        Some(falta) => tf!("Para «{titulo}» faltan {}", formato::tamano(falta)),
        None => tf!("Ya cabe «{titulo}»"),
    };
    row()
        .key("para-lo-que-no-cabia")
        .role("status")
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(12.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .fill(l.tk.fill[1])
        .child(
            text(dicho)
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap()
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0),
        )
        .children(falta.is_none().then(|| {
            Button::new(t!("Descargarla ahora"))
                .skin(principal(&l.k, &l.tk))
                .on_press(despejar::seguir)
                .build(&l.k)
                .key("bajar-lo-que-no-cabia")
        }))
}

/// Lo que ya se ha tirado y aún ocupa.
fn la_papelera(s: &State, l: &Lienzo) -> Option<El> {
    let (apuntes, bytes) = despejar::en_la_papelera(s);
    if bytes == 0 {
        return None;
    }
    Some(
        row()
            .key("vaciar-desde-aqui")
            .w_full()
            .gap(12.0)
            .items_center()
            .child(
                dato(
                    l,
                    tf!(
                        "En la Papelera hay {} que has tirado desde aquí. Se liberan al vaciarla.",
                        formato::tamano(bytes)
                    ),
                )
                .max_lines(0)
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0),
            )
            .child(
                Button::new(t!("Vaciar…"))
                    .on_press(move |s: &mut State| {
                        acciones::preguntar_vaciar(s, apuntes.clone());
                    })
                    .build(&l.k)
                    .label(t!("Vaciar de la Papelera lo tirado desde Undaload"))
                    .key("vaciar-papelera-aqui"),
            ),
    )
}

fn candidata(s: &State, l: &Lienzo, c: &Candidata, i: usize) -> El {
    let puesta = c
        .ids
        .iter()
        .all(|id| s.biblioteca.despejar.elegidas.contains(id));
    let mut detalle = Vec::new();
    if c.ids.len() > 1 {
        detalle.push(c.clase.cuenta(c.ids.len()));
    } else {
        detalle.push(c.clase.uno().to_owned());
    }
    if c.visto {
        detalle.push(t!("ya visto").to_owned());
    }
    if c.repetido {
        detalle.push(t!("hay otro igual").to_owned());
    }
    if c.se_comparte {
        detalle.push(t!("se dejará de compartir").to_owned());
    }
    // Lo que mide y lo que se recupera no siempre es lo mismo: manda lo segundo.
    let (cifra, nota) = match c.recupera {
        Some(0) => (
            t!("Nada").to_owned(),
            Some(t!("comparte sitio con otra copia")),
        ),
        Some(bytes) if bytes < c.ocupa * 9 / 10 => (
            formato::tamano(bytes),
            Some(t!("el resto lo comparte con otra copia")),
        ),
        Some(bytes) => (formato::tamano(bytes), None),
        None => (formato::tamano(c.ocupa), None),
    };
    detalle.extend(nota.map(str::to_owned));
    let (ids, suyos) = (c.ids.clone(), c.ids.clone());
    let fila = row()
        .key(format!("candidata-{}", c.ids[0]))
        .role("listitem")
        .w_full()
        .min_h(l.k.text_size(48.0))
        .py(4.0)
        .gap(12.0)
        .items_center()
        .children((i > 0).then(|| el().absolute(0.0, 0.0).w_full().inert().child(linea(l))))
        .child(
            Checkbox::new(puesta)
                .label(crate::idioma::dicho(match c.recupera {
                    Some(0) => tf!("Quitar {}, que no libera sitio", c.titulo),
                    _ => tf!("Quitar {}, que libera {cifra}", c.titulo),
                }))
                .label_with(|_, _| el())
                .on_toggle(move |s: &mut State| despejar::alternar(s, &ids))
                .build(&l.k)
                .min_h(DIANA)
                .key("quitar-esta"),
        )
        .child(
            icon(c.clase.icono(), l.dibujo(16.0))
                .color(l.tk.tinta[1])
                .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(c.titulo.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(dato(l, detalle.join(" · ")).color(l.tk.tinta[2]).truncate()),
        )
        .child(
            text(cifra)
                .font(l.k.ty.ui_medium)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[0]),
        )
        // Antes de tirarlo se puede mirar qué es.
        .on_secondary_press(move |s: &mut State, donde, tx: &mut Tx| {
            acciones::abrir_menu(s, suyos.clone(), donde, tx);
        });
    super::con_la_ola(s, l, fila, &c.ids, None)
}

/// Lo que pasaría con lo elegido. Se queda abajo, a la vista, aunque la lista sea larga.
fn lo_elegido(s: &State, l: &Lienzo) -> Option<El> {
    let n = s.biblioteca.despejar.elegidas.len();
    if n == 0 {
        return None;
    }
    let recupera = despejar::con_lo_elegido(s);
    let dicho = recupera.map_or_else(
        || t!("Midiendo lo que ocupan").to_owned(),
        |bytes| tf!("Liberas {}", formato::tamano(bytes)),
    );
    let sin_copia = repetidos::se_van_todas(s, &s.biblioteca.despejar.elegidas).map(|de| {
        text(tf!("No quedará ninguna copia de {de}"))
            .key("sin-copia")
            .font(l.k.ty.text_small_medium)
            .color(l.tk.warn)
            .wrap()
    });
    Some(
        col()
            .key("lo-elegido")
            .w_full()
            .px(margen(l))
            .child(linea(l))
            .child(
                row()
                    .w_full()
                    .max_w(ANCHO_AJUSTES)
                    .py(12.0)
                    .gap(12.0)
                    .items_center()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(1.0)
                            .role("status")
                            .child(
                                text(dicho)
                                    .font(l.k.ty.ui_medium)
                                    .color(l.tk.tinta[0])
                                    .truncate(),
                            )
                            .children(sin_copia)
                            .child(
                                dato(l, t!("Al vaciar la Papelera. Hasta entonces se deshace"))
                                    .max_lines(0),
                            ),
                    )
                    .child(
                        Button::new(t!("A la Papelera"))
                            .skin(crate::vista::piezas::peligro(&l.k))
                            .disabled(s.biblioteca.en_marcha.is_some())
                            .on_press(despejar::tirar)
                            .build(&l.k)
                            .key("tirar-lo-elegido"),
                    ),
            ),
    )
}

fn encabezado(l: &Lienzo, titulo: &str, detalle: Option<String>) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_baseline()
        .child(
            text(titulo.to_owned())
                .role("heading")
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0]),
        )
        .children(detalle.map(|d| dato(l, d).color(l.tk.tinta[2])))
}

/// Desde qué parte del total merece su sitio; lo demás se junta.
const SE_VE: f32 = 0.01;
/// Lo que mide de alto la barra que lo cuenta todo.
const BARRA: f32 = 12.0;

/// De qué color va cada una en la barra: las cuatro aguas y, para las que siguen, un gris.
fn agua_de(l: &Lienzo, puesto: usize) -> rune::Color {
    l.tk.puntos.get(puesto).copied().unwrap_or(l.tk.tinta[2])
}

/// Todo lo que ocupa, en una barra: cada clase, su trozo.
fn repartido(s: &State, l: &Lienzo, partes: &[f32], otras: f32) -> El {
    let trozo = |parte: f32, color: rune::Color| {
        let agua = el().absolute(0.0, 0.0).w_full().h_full().fill(color);
        el().h_full()
            .grow(parte)
            .flex_basis(0.0)
            .min_w(2.0)
            .child(tramar(&[color; 4], &s.oceano, agua, 3.5))
    };
    row()
        .key("reparto")
        .w_full()
        .h(BARRA)
        .gap(2.0)
        .radius(BARRA / 2.0)
        .clip_rounded(BARRA / 2.0)
        .a11y_hidden()
        .children(
            partes
                .iter()
                .enumerate()
                .map(|(i, p)| trozo(*p, agua_de(l, i))),
        )
        .children((otras > 0.0).then(|| trozo(otras.max(0.004), l.tk.tinta[3])))
}

/// Lo que ocupa cada clase, de más a menos: la barra y su leyenda.
fn por_clases(s: &State, l: &Lienzo) -> El {
    let b = &s.biblioteca;
    let mut clases: Vec<(Clase, usize, u64)> = b
        .cuentas
        .clases
        .iter()
        .map(|(c, (n, bytes))| (*c, *n, *bytes))
        .collect();
    clases.sort_by_key(|(_, _, bytes)| std::cmp::Reverse(*bytes));
    let total = b.cuentas.bytes;
    let parte = |bytes: u64| bytes as f32 / total.max(1) as f32;
    let grandes = clases
        .iter()
        .take_while(|(_, _, b)| parte(*b) >= SE_VE)
        .count();
    let partes: Vec<f32> = clases[..grandes]
        .iter()
        .map(|(_, _, b)| parte(*b))
        .collect();
    let pequenas = clases.len() - grandes;
    let suman: u64 = clases[grandes..].iter().map(|(_, _, b)| b).sum();
    // Una sola no se pliega: ocuparía lo mismo.
    let plegadas = pequenas > 1 && !b.espacio_entero;
    if plegadas {
        clases.truncate(grandes);
    }

    col()
        .w_full()
        .gap(6.0)
        .child(encabezado(l, t!("Lo que ocupa"), Some(formato::tamano(total))).pb(4.0))
        .child(repartido(s, l, &partes, parte(suman)).mb(6.0))
        .children(clases.into_iter().enumerate().map(|(i, (c, n, bytes))| {
            let color = if i < grandes {
                agua_de(l, i)
            } else {
                l.tk.tinta[3]
            };
            row()
                .key(format!("ocupa-{}", c.id()))
                .role("button")
                .label(crate::idioma::dicho(tf!(
                    "{}, {:.0} %, {} en {}. Verlos de mayor a menor",
                    c.titulo(),
                    parte(bytes) * 100.0,
                    formato::tamano(bytes),
                    match n {
                        1 => t!("1 elemento").to_owned(),
                        n => tf!("{} elementos", formato::cantidad(n as u64)),
                    }
                )))
                .w_full()
                .h(l.k.text_size(34.0))
                .px(8.0)
                .gap(12.0)
                .items_center()
                .radius(l.tk.r_ctl)
                .hover_fill(l.tk.fill[0])
                .press_scale(0.995)
                .on_press(move |s: &mut State| {
                    biblioteca::ir(s, Sitio::Clase(c));
                    biblioteca::gustar(s, |g| {
                        g.orden = biblioteca::Orden::Tamano;
                        g.al_reves = false;
                    });
                })
                .child(el().w(8.0).h(8.0).radius(2.0).fill(color))
                .child(icon(c.icono(), l.dibujo(16.0)).color(l.tk.tinta[1]))
                .child(
                    text(c.titulo())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .children((i < grandes).then(|| {
                    dato(l, tf!("{:.0} %", parte(bytes) * 100.0))
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[2])
                }))
                .child(
                    row()
                        .w(76.0)
                        .justify_end()
                        .child(dato(l, formato::tamano(bytes)).font_features([(*b"tnum", 1)])),
                )
        }))
        .children(plegadas.then(|| {
            let dicho = tf!("Otras {pequenas}");
            row()
                .key("ocupa-otras")
                .role("button")
                .label(crate::idioma::dicho(tf!(
                    "Ver las otras {pequenas}, que suman {}",
                    formato::tamano(suman)
                )))
                .w_full()
                .h(l.k.text_size(34.0))
                .px(8.0)
                .gap(12.0)
                .items_center()
                .radius(l.tk.r_ctl)
                .hover_fill(l.tk.fill[0])
                .press_scale(0.995)
                .on_press(|s: &mut State| s.biblioteca.espacio_entero = true)
                .child(el().w(8.0).h(8.0).radius(2.0).fill(l.tk.tinta[3]))
                .child(icon(&icons::DESPLEGAR, l.dibujo(16.0)).color(l.tk.tinta[1]))
                .child(
                    text(dicho)
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[1])
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(dato(l, formato::tamano(suman)).font_features([(*b"tnum", 1)]))
        }))
}

fn los_repetidos(s: &State, l: &Lienzo) -> El {
    let caja = col().key("repetidos").w_full().gap(12.0);
    let explicacion =
        t!("Archivos con los mismos bytes en más de un sitio. Que se llamen parecido no cuenta.");
    match &s.biblioteca.repetidos.paso {
        Paso::Nada => caja
            .child(encabezado(l, t!("Repetidos"), None))
            .child(dato(l, explicacion).max_lines(0))
            .child(
                row().child(
                    Button::new(t!("Buscar repetidos"))
                        .on_press(repetidos::buscar)
                        .build(&l.k)
                        .key("buscar-repetidos"),
                ),
            ),
        Paso::Buscando(van, total) => {
            let por_donde = if *total == 0 {
                t!("Mirando qué mide lo mismo").to_owned()
            } else {
                tf!(
                    "Comparando {} de {}",
                    formato::cantidad(*van as u64),
                    formato::cantidad(*total as u64)
                )
            };
            caja.child(encabezado(l, t!("Repetidos"), None)).child(
                row()
                    .w_full()
                    .gap(12.0)
                    .items_center()
                    .child(crate::vista::marea::olita(l))
                    .child(dato(l, por_donde).grow(1.0))
                    .child(
                        Button::new(t!("Parar"))
                            .variant(ButtonVariant::Ghost)
                            .control_size(ControlSize::Small)
                            .on_press(repetidos::parar)
                            .build(&l.k)
                            .key("parar-repetidos"),
                    ),
            )
        }
        Paso::Listo(_) => {
            let hay = repetidos::vigentes(s);
            if hay.is_empty() {
                return caja
                    .child(encabezado(l, t!("Repetidos"), None))
                    .child(dato(l, t!("No hay nada repetido.")).max_lines(0));
            }
            let recupera: u64 = hay
                .iter()
                .map(|g| g.se_recupera(repetidos::queda(s, g)))
                .sum();
            let sobran = hay.len().saturating_sub(GRUPOS);
            caja.child(encabezado(
                l,
                t!("Repetidos"),
                Some(tf!("puedes recuperar {}", formato::tamano(recupera))),
            ))
            .child(dato(l, explicacion).max_lines(0))
            .children(hay.iter().take(GRUPOS).map(|g| grupo(s, l, g)))
            .children((sobran > 0).then(|| dato(l, tf!("Y {sobran} más, que ocupan menos."))))
        }
    }
}

fn grupo(s: &State, l: &Lienzo, g: &Iguales) -> El {
    let b = &s.biblioteca;
    let primero = g.elementos[0].id;
    let queda = repetidos::queda(s, g);
    let recupera = g.se_recupera(queda);
    let titulo = b.ficha(queda).map_or_else(String::new, |f| {
        if !f.con_lo_demas(b.sale) {
            t!("Algo de Adultos").to_owned()
        } else {
            f.l.titulo.clone()
        }
    });
    let opciones = g.elementos.iter().enumerate().filter_map(|(i, c)| {
        let f = b.ficha(c.id)?;
        let puesta = c.id == queda;
        let id = c.id;
        // De lo de adultos que va aparte, ni el nombre ni la carpeta: se distinguen por cuándo llegaron.
        let (nombre, carpeta) = if !f.con_lo_demas(b.sale) {
            let cuando = formato::fecha(f.e.anadido);
            (tf!("Copia {}", i + 1), tf!("Del {cuando}"))
        } else {
            let nombre = f.e.ruta.file_name().unwrap_or_default();
            let carpeta = f.e.ruta.parent().unwrap_or(&f.e.ruta);
            (
                nombre.to_string_lossy().into_owned(),
                formato::ruta_visible(carpeta),
            )
        };
        let comparte = f.e.descarga.is_some();
        let marca = el().w(16.0).h(16.0).radius(8.0).center().border(
            if puesta { 5.0 } else { 1.0 },
            if puesta {
                l.tk.accent_fill
            } else {
                l.tk.tinta[2]
            },
        );
        Some(
            row()
                .key(format!("queda-{id}"))
                .role("radio")
                .label(crate::idioma::dicho(tf!("Se queda {nombre}, en {carpeta}")))
                .checked(puesta)
                .w_full()
                .min_h(l.k.text_size(38.0))
                .px(8.0)
                .py(4.0)
                .gap(12.0)
                .items_center()
                .radius(l.tk.r_ctl)
                .hover_fill(l.tk.fill[0])
                .on_press(move |s: &mut State| repetidos::elegir(s, primero, id))
                .on_secondary_press(move |s: &mut State, donde, tx: &mut Tx| {
                    acciones::abrir_menu(s, vec![id], donde, tx);
                })
                .child(marca)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(nombre).font(l.k.ty.ui).color(l.tk.tinta[0]).truncate())
                        .child(dato(l, carpeta).color(l.tk.tinta[2]).truncate()),
                )
                .children(comparte.then(|| dato(l, t!("De una descarga")).color(l.tk.tinta[2])))
                .children(puesta.then(|| dato(l, t!("Se queda")).color(l.tk.accent))),
        )
    });
    let nota = if recupera == 0 {
        t!("Quitar uno no libera nada: comparten el mismo sitio en el disco").to_owned()
    } else {
        tf!("Liberas {}", formato::tamano(recupera))
    };
    let accion = if g.elementos.len() == 2 {
        t!("Tirar el otro")
    } else {
        t!("Tirar los demás")
    };
    col()
        .key(format!("iguales-{primero}"))
        .w_full()
        .gap(4.0)
        .child(linea(l))
        .child(
            row()
                .w_full()
                .pt(10.0)
                .gap(12.0)
                .items_center()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(titulo.clone())
                                .font(l.k.ty.ui_medium)
                                .color(l.tk.tinta[0])
                                .truncate(),
                        )
                        .child(
                            dato(
                                l,
                                tf!(
                                    "{} iguales de {} · {nota}",
                                    g.elementos.len(),
                                    formato::tamano(g.tamano)
                                ),
                            )
                            .max_lines(0),
                        ),
                )
                .child(
                    Button::new(crate::idioma::dicho(accion))
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut State| repetidos::tirar_los_demas(s, primero))
                        .build(&l.k)
                        .label(crate::idioma::dicho(format!("{accion}: {titulo}")))
                        .key("tirar-los-demas"),
                ),
        )
        .child(
            col()
                .w_full()
                .role("radiogroup")
                .label(crate::idioma::dicho(tf!("Cuál se queda de {titulo}")))
                .children(opciones),
        )
}
