//! La biblioteca de música: discos, artistas, canciones, géneros, listas y audiolibros.

use std::path::PathBuf;
use std::rc::Rc;

use crate::idioma::text;
use rune::{El, GrowthSpec, Key, KeyEvent, PopupAnchor, TextStyle, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, TextInput};
use undaload_engines::musica::{Lista, PorQue, Reglas};

use super::super::Lienzo;
use super::super::biblioteca::{
    boton_de_la_ficha, con_lo_que_se_suelta, con_su_ficha, lateral, suave, vacia,
};
use super::super::dialogos;
use super::super::piezas::{Desliza, cabecera_con_vuelta, cuenta, margen, mensaje, principal};
use super::super::portadas;
use super::{
    boton, cuadro, de_la_fila, de_un_disco, es_la_fila, ficha, una_parada, una_parada_que_avisa,
};
use crate::biblioteca::{Toque, acciones, al_lado};
use crate::estampas::Foto;
use crate::formato;
use crate::icons;
use crate::menus::{self, Hoja, Linea};
use crate::musica::indice::{Album, Columna, Grupo, Indice, Junta};
use crate::musica::listas::{self, Abierta, Pestana, SOLAS};
use crate::musica::{self, etiquetar};
use crate::state::State;
use crate::vista::piezas::Dice as _;

pub(super) const ANCHO: f32 = 1_240.0;
/// Lo que mide en una fila un botón que es solo un dibujo.
const BOTON: f32 = 24.0;
/// Alto de una canción en la lista.
const FILA: f32 = 44.0;
/// Alto de un artista, un género o una lista.
const FILA_ALTA: f32 = 60.0;

/// La sección entera. Lo que flota va en `capas`.
pub fn seccion(s: &State, l: &Lienzo, capas: &mut Vec<El>) -> El {
    con_lo_que_se_suelta(con_su_ficha(s, l, |l| por_dentro(s, l, capas)))
}

fn por_dentro(s: &State, l: &Lienzo, capas: &mut Vec<El>) -> El {
    capas.extend(super::editar::cuadro(s, l));
    capas.extend(escribir_lista(s, l));
    let m = &s.musica;
    // Dentro de un disco o de una lista, la flecha va delante del título, como en las demás.
    let de_fuera = m.vista.pestana == Pestana::Podcast;
    let dentro_de_algo =
        m.vista.abierta.is_some() || de_fuera && super::podcast::abierto(s).is_some();
    let vuelta = dentro_de_algo.then(|| {
        boton(&icons::VOLVER, tf!("Volver a {}", m.vista.pestana.titulo()))
            .on_press(listas::volver)
            .build(&l.k)
            .key("volver-de-dentro")
    });
    let titulo = if vuelta.is_some() {
        crate::idioma::dicho(m.vista.pestana.titulo())
    } else {
        t!("Música").to_owned()
    };
    let (exterior, interior) = cabecera_con_vuelta(l, &titulo, ANCHO, vuelta);
    // Con la letra grande no caben con el título, y lo que hace falta es saber dónde se está.
    let caben = !l.compacto && l.panel / l.k.text_scale() >= 480.0;
    let cuentas = (!m.indice.canciones.is_empty() && caben && !de_fuera).then(|| {
        text(lo_que_hay(&m.indice))
            .font(l.k.ty.ui)
            .font_features([(*b"tnum", 1)])
            .color(l.tk.tinta[1])
            .truncate()
    });
    let deshacer = etiquetar::se_puede_deshacer(s).map(|que| {
        boton(
            &icons::DESHACER,
            tf!("Deshacer el cambio de etiquetas de {que}"),
        )
        .on_press(etiquetar::deshacer)
        .build(&l.k)
        .key("deshacer-etiquetas")
    });
    let interior = interior
        .children(deshacer)
        .children((m.guardada && !m.cola.vacia()).then(|| {
            Button::new(t!("Volver a la cola"))
                .trailing(cuenta(l, m.cola.temas().len()))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| {
                    s.musica.guardada = false;
                    musica::guardar_cola(s);
                })
                .build(&l.k)
                .key("volver-a-la-cola")
        }))
        .children(cuentas)
        .children((!l.compacto && listas::se_listan_canciones(s)).then(|| boton_de_la_ficha(s, l)))
        .child(
            boton(&icons::MAS_OPCIONES, t!("Carpetas y listas de música"))
                .on_press(|s: &mut State, tx: &mut Tx| {
                    menus::abrir(s, menus::Sobre::Fondo(s.pantalla), "mas-musica", tx);
                })
                .build(&l.k)
                .key("mas-musica"),
        );
    let base = col()
        .key("musica")
        .w_full()
        .h_full()
        .child(exterior.child(interior))
        // En una ventana estrecha no está el lateral: por aquí se va a los demás apartados.
        .children((l.compacto && !vacia(s)).then(|| lateral::tira(s, l)));
    // Se puede oír la radio sin tener ni una canción.
    let hay_de_fuera = de_fuera || !m.podcast.seguidos.is_empty();
    if m.fichas.is_empty() && m.listas.is_empty() && !hay_de_fuera {
        return base.child(mensaje(
            s,
            l,
            if m.leida { t!("Aún no hay música") } else { t!("Mirando tu música") },
            t!("Lo que descargues aparecerá aquí por artista, disco y género. También puedes añadir la carpeta \
             donde ya la tienes: no se mueve ni se cambia nada."),
            m.leida.then(|| {
                row()
                    .gap(8.0)
                    .flex_wrap()
                    .justify_center()
                    .child(
                        Button::new(t!("Añadir una carpeta…"))
                            .control_size(ControlSize::Large)
                            .skin(principal(&l.k, &l.tk))
                            .icon(&icons::CARPETA)
                            .on_press(acciones::elegir_carpeta)
                            .build(&l.k)
                            .key("anadir-carpeta-musica"),
                    )
                    .child(
                        Button::new(Pestana::Podcast.titulo())
                            .variant(ButtonVariant::Ghost)
                            .control_size(ControlSize::Large)
                            .on_press(|s: &mut State| listas::mirar(s, Pestana::Podcast))
                            .build(&l.k)
                            .key("ir-a-los-podcast"),
                    )
            }),
        ));
    }
    if let Some(abierta) = &m.vista.abierta {
        return base.child(dentro(s, l, abierta));
    }
    if let Some(suyo) = super::podcast::abierto(s).filter(|_| de_fuera) {
        return base.child(super::podcast::dentro(s, l, suyo));
    }
    let cuerpo = match m.vista.pestana {
        Pestana::Discos => rejilla(s, l, false),
        Pestana::Audiolibros => rejilla(s, l, true),
        Pestana::Artistas => grupos(s, l, Junta::Artistas),
        Pestana::Generos => {
            let junta = m.vista.junta(&m.indice).unwrap_or_default();
            return base
                .child(pestanas(s, l))
                .children(por_que(s, l, junta))
                .child(grupos(s, l, junta));
        }
        Pestana::Canciones => {
            let van = listas::canciones_a_la_vista(s);
            let lista = canciones(s, l, van, None);
            return base
                .child(pestanas(s, l))
                .children(cabeceras(s, l))
                .child(lista);
        }
        Pestana::Listas => todas_las_listas(s, l),
        Pestana::Podcast => super::podcast::pestana(s, l),
    };
    base.child(pestanas(s, l)).child(cuerpo)
}

fn cuantas(n: usize, una: &str, varias: &str) -> String {
    format!(
        "{} {}",
        formato::cantidad(n as u64),
        if n == 1 { una } else { varias }
    )
}

/// «91 canciones · 9 discos · 1 audiolibro en 3 partes»: sumadas, son los archivos que cuenta el lateral.
fn lo_que_hay(i: &Indice) -> String {
    let mut dicho = vec![
        cuantas(i.canciones.len(), t!("canción"), t!("canciones")),
        cuantas(i.albumes.len(), t!("disco"), t!("discos")),
    ];
    let partes = i.dicho.len() - i.canciones.len();
    if partes > 0 {
        let libros = cuantas(i.libros.len(), t!("audiolibro"), t!("audiolibros"));
        dicho.push(if partes == i.libros.len() {
            libros
        } else {
            tf!("{libros} en {} partes", formato::cantidad(partes as u64))
        });
    }
    dicho.join(" · ")
}

fn pestanas(s: &State, l: &Lienzo) -> El {
    let v = &s.musica.vista;
    let tira = row()
        .key("pestanas-musica")
        .role("group")
        .label(t!("Cómo se mira"))
        .grow(1.0)
        .min_w(0.0)
        .deslizar_de_lado()
        .gap(4.0)
        .py(if l.compacto { 0.0 } else { 6.0 })
        .children(Pestana::TODAS.map(|p| {
            if l.compacto {
                // Encima va la tira de apartados: con el mismo dibujo no se sabría cuál manda.
                return con_raya(l, p.titulo(), v.pestana == p)
                    .on_press(move |s: &mut State| listas::mirar(s, p));
            }
            ficha(l, p.titulo(), v.pestana == p, move |s: &mut State| {
                listas::mirar(s, p);
            })
        }));
    // Los pódcast tienen el suyo, que busca también fuera: dos juntos no se sabía cuál era cuál.
    let buscar = (v.pestana != Pestana::Podcast).then(|| {
        let campo = TextInput::new(&v.filtro)
            .label(t!("Buscar en tu música"))
            .placeholder(super::super::piezas::ayuda(t!("Buscar en tu música")))
            .width(None)
            .on_edit(|s: &mut State| &mut s.musica.vista.filtro)
            // Lo elegido que deja de verse no se queda elegido a escondidas.
            .on_change(|s: &mut State, _: &mut Tx| {
                crate::biblioteca::soltar(s);
            })
            .build(&l.k);
        super::super::campo::de_aqui(s, campo, "filtro-musica", &v.filtro, None)
    });
    let caja = if l.compacto {
        col()
            .w_full()
            .gap(12.0)
            .child(row().w_full().child(tira))
            .children(buscar.map(|b| b.w_full()))
    } else {
        row()
            .w_full()
            .gap(16.0)
            .items_center()
            .child(tira)
            .children(buscar.map(|b| b.w(230.0)))
    };
    row()
        .w_full()
        .justify_center()
        .px(margen(l))
        .pt(if l.compacto { 4.0 } else { 0.0 })
        .pb(if l.compacto { 16.0 } else { 8.0 })
        .child(caja.max_w(ANCHO))
}

/// Por género, por década o por compositor. Solo lo que dicen las canciones que hay; si no dicen nada más, no sale.
fn por_que(s: &State, l: &Lienzo, puesta: Junta) -> Option<El> {
    let i = &s.musica.indice;
    let hay: Vec<Junta> = Junta::DE_GENEROS
        .into_iter()
        .filter(|j| j.sirve(i))
        .collect();
    if hay.len() < 2 || i.albumes.is_empty() {
        return None;
    }
    let tira = row()
        .key("por-que-se-juntan")
        .role("group")
        .label(t!("Por qué se juntan"))
        .w_full()
        .max_w(ANCHO)
        .gap(4.0)
        // Su texto empieza donde los demás.
        .ml(if l.compacto { 0.0 } else { -8.0 })
        .children(hay.into_iter().map(|j| {
            let cambiar = move |s: &mut State| listas::mirar_por(s, j);
            // Al revés que las pestañas de encima: con el mismo dibujo no se sabría cuál manda.
            let suya = if l.compacto {
                ficha(l, j.titulo(), j == puesta, cambiar)
            } else {
                con_raya(l, j.titulo(), j == puesta).on_press(cambiar)
            };
            // De oído, «Géneros» a secas es la pestaña de encima.
            suya.label(crate::idioma::dicho(tf!("Juntar por: {}", j.titulo())))
        }));
    let suya = row()
        .w_full()
        .justify_center()
        .px(margen(l))
        .pb(8.0)
        .child(tira);
    Some(suya)
}

/// Una pestaña de segundo nivel: solo su nombre y, debajo de la puesta, una raya.
fn con_raya(l: &Lienzo, nombre: &str, puesta: bool) -> El {
    col()
        .key(format!("ficha-{nombre}"))
        .role("button")
        .label(crate::idioma::dicho(nombre.to_owned()))
        .checked(puesta)
        .h(l.k.text_size(28.0))
        .px(8.0)
        .center()
        .press_scale(0.97)
        .child(
            text(nombre.to_owned())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[usize::from(!puesta)]),
        )
        .children(puesta.then(|| {
            el().h(2.0)
                .radius(1.0)
                .fill(l.tk.tinta[0])
                .pin(Some(8.0), None, Some(8.0), Some(0.0))
        }))
}

/// Lo que se desliza, con sitio abajo para lo que flota.
pub(super) fn deslizar(l: &Lienzo, clave: &'static str) -> El {
    col()
        .key(clave)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(margen(l))
        .pb(24.0)
        .items_center()
        .deslizar(l)
}

/// Lo que una fila se sale por cada lado: así su texto empieza donde empieza todo, y lo que se sale es su fondo.
pub(super) const SALE: f32 = 10.0;

/// Lo mismo para una lista de filas.
pub(super) fn deslizar_filas(l: &Lienzo, clave: &'static str) -> El {
    deslizar(l, clave).px(margen(l) - SALE)
}

/// Una fila a la que se llega tecleando su nombre.
struct Alcance {
    nombre: String,
    /// Lo que se enseña al llegar, y lo que coge el teclado.
    a_la_vista: String,
    foco: (String, String),
}

/// Lo que se recorre ahora: con qué nombre se recuerda la fila, la clave de lo que se desliza y las filas en su orden.
fn lo_que_se_recorre(s: &State) -> Option<(&'static str, &'static str, Vec<Alcance>)> {
    let (v, indice) = (&s.musica.vista, &s.musica.indice);
    if listas::se_listan_canciones(s) {
        let van = listas::las_que_se_listan(s).into_iter().enumerate();
        let filas = van.map(|(puesto, i)| {
            let clave = listas::clave_de_fila(puesto, i);
            Alcance {
                nombre: indice.dicho[i].titulo.clone(),
                a_la_vista: clave.clone(),
                foco: (clave, "elegir-cancion".to_owned()),
            }
        });
        return Some((listas::CANCIONES, listas::CANCIONES, filas.collect()));
    }
    let palabras = listas::palabras(s);
    match v.pestana {
        Pestana::Discos | Pestana::Audiolibros => {
            let libros = v.pestana == Pestana::Audiolibros;
            let (todos, lista) = if libros {
                (&indice.libros, "rejilla-libros")
            } else {
                (&indice.albumes, "rejilla-discos")
            };
            let van = discos_que_van(indice, libros, &palabras);
            let columnas = v.por_renglon.get().max(1);
            let filas = van.iter().enumerate().map(|(puesto, i)| {
                let primero = &todos[van[puesto - puesto % columnas]];
                Alcance {
                    nombre: todos[*i].titulo.clone(),
                    a_la_vista: format!("discos-{}", primero.clave),
                    foco: (lista.to_owned(), format!("disco-{}", todos[*i].clave)),
                }
            });
            Some((lista, lista, filas.collect()))
        }
        Pestana::Artistas | Pestana::Generos => {
            let junta = v.junta(indice)?;
            let (todos, lista) = (junta.grupos(indice), lista_de(junta));
            let van = grupos_que_van(indice, junta, &palabras).into_iter();
            let filas = van.map(|i| {
                let clave = format!("grupo-{}", todos[i].nombre);
                Alcance {
                    nombre: todos[i].nombre.clone(),
                    a_la_vista: clave.clone(),
                    foco: (clave, "abrir-grupo".to_owned()),
                }
            });
            Some(("grupos", lista, filas.collect()))
        }
        Pestana::Canciones | Pestana::Listas | Pestana::Podcast => None,
    }
}

/// Se teclea un nombre y se va a él, como en la Biblioteca. La misma letra repetida pasa de uno a otro.
pub(in crate::vista) fn teclear(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Key::Text(letra) = &ev.key else {
        return false;
    };
    let con_otra = ev.mods.cmd || ev.mods.ctrl || ev.mods.alt;
    if con_otra || tx.text_focused() || !super::super::biblioteca::se_teclea(s, letra) {
        return false;
    }
    let Some((cual, lista, filas)) = lo_que_se_recorre(s) else {
        return false;
    };
    let (busca, pasa) = crate::biblioteca::lo_tecleado(s, letra);
    let desde = match s.musica.vista.fila {
        (en, fila) if en == cual => (fila + usize::from(pasa)).min(filas.len()),
        _ => 0,
    };
    let casa = |i: &usize| formato::llano(&filas[*i].nombre).starts_with(&busca);
    let Some(i) = (desde..filas.len()).chain(0..filas.len()).find(casa) else {
        return true;
    };
    s.musica.vista.fila = (cual, i);
    if cual == listas::CANCIONES
        && let Some(cancion) = listas::las_que_se_listan(s).get(i)
    {
        al_lado::seguir_a_la_flecha(s, *cancion, tx);
    }
    let Alcance {
        a_la_vista, foco, ..
    } = &filas[i];
    tx.scroll_into_view_in(lista, a_la_vista.clone());
    tx.focus_when_shown_in(foco.0.clone(), foco.1.clone(), true);
    true
}

fn nada_casa(s: &State, l: &Lienzo) -> El {
    let escrito = s.musica.vista.filtro.text.trim();
    if escrito.is_empty() {
        let (titulo, explica) = match s.musica.vista.pestana {
            Pestana::Audiolibros => (
                t!("No hay audiolibros"),
                t!(
                    "Los archivos .m4b y lo que esté en una carpeta de audiolibros aparecen aquí. De cualquier disco \
                 puedes decir que lo es desde su menú."
                ),
            ),
            _ => (
                t!("Aquí no hay nada todavía"),
                t!("Lo que descargues o añadas irá apareciendo."),
            ),
        };
        return mensaje(s, l, titulo, explica, None);
    }
    mensaje(
        s,
        l,
        &tf!("Nada con «{escrito}»"),
        t!("Se busca en el título, el artista, el disco y el género."),
        None,
    )
}

// ---------------------------------------------------------------------------------------------------------------
// Discos y libros

/// Los discos, o los libros, que casan con lo escrito.
fn discos_que_van(indice: &Indice, libros: bool, palabras: &[String]) -> Vec<usize> {
    let todos = if libros {
        &indice.libros
    } else {
        &indice.albumes
    };
    let casa = |a: &Album| a.canciones.iter().any(|i| indice.casa(*i, palabras));
    let van = todos.iter().enumerate().filter(|(_, a)| casa(a));
    van.map(|(i, _)| i).collect()
}

fn rejilla(s: &State, l: &Lienzo, libros: bool) -> El {
    let indice = s.musica.indice.clone();
    let palabras = listas::palabras(s);
    let van = discos_que_van(&indice, libros, &palabras);
    if van.is_empty() {
        return nada_casa(s, l);
    }
    let ancho = (l.panel - 2.0 * margen(l)).min(ANCHO);
    let hueco = if l.compacto { 14.0 } else { 20.0 };
    let quiere = if l.compacto { 150.0 } else { 168.0 };
    let columnas = ((ancho + hueco) / (quiere + hueco)).floor().max(2.0);
    let lado = ((ancho + hueco) / columnas - hueco).floor();
    let alto = lado + l.k.text_size(if libros { 66.0 } else { 52.0 });
    let filas = van.len().div_ceil(columnas as usize);
    let (lienzo, columnas) = (l.clone(), columnas as usize);
    s.musica.vista.por_renglon.set(columnas);
    let (van, claves) = (Rc::new(van), indice.clone());
    let suyos = Rc::clone(&van);
    deslizar(
        l,
        if libros {
            "rejilla-libros"
        } else {
            "rejilla-discos"
        },
    )
    .child(
        col()
            .w(ancho)
            .role("list")
            .label(crate::idioma::dicho(if libros {
                t!("Audiolibros")
            } else {
                t!("Discos")
            }))
            .growth(GrowthSpec::default())
            .virtual_rows(
                filas,
                alto + hueco,
                move |_: &State, fila| {
                    let todos = if libros {
                        &claves.libros
                    } else {
                        &claves.albumes
                    };
                    let primero = van.get(fila * columnas).and_then(|i| todos.get(*i));
                    format!("discos-{}", primero.map_or("", |a| a.clave.as_str())).into()
                },
                move |s: &State, fila| {
                    let todos = if libros {
                        &s.musica.indice.libros
                    } else {
                        &s.musica.indice.albumes
                    };
                    let de = fila * columnas;
                    row().w_full().h(alto + hueco).gap(hueco).children(
                        suyos
                            .iter()
                            .skip(de)
                            .take(columnas)
                            .filter_map(|i| todos.get(*i))
                            .map(|a| disco(s, &lienzo, a, lado))
                            .collect::<Vec<_>>(),
                    )
                },
            ),
    )
}

fn caratula_de(s: &State, l: &Lienzo, a: &Album, lado: f32, radio: f32) -> El {
    let ruta = s
        .musica
        .fichas
        .get(a.con_caratula)
        .map(|c| c.pieza.ruta.as_path());
    let foto = ruta.map_or(Foto::No, |r| musica::foto_de_caratula(s, r));
    cuadro(s, l, foto, de_un_disco(a), lado, radio)
}

fn disco(s: &State, l: &Lienzo, a: &Album, lado: f32) -> El {
    let que = Abierta::Album(a.clave.clone());
    let (abrir, tocar, menu, con_teclado) = (que.clone(), que.clone(), que.clone(), que);
    let nombre = tf!("{}, de {}", a.titulo, a.artista);
    // Lo mismo que se ve debajo, aunque ahí no quepa entero.
    let leido = [Some(nombre.clone()), a.de_la_serie(), a.quien_lo_lee()];
    let leido: Vec<String> = leido.into_iter().flatten().collect();
    let avance = a.libro.then(|| avance(s, a)).flatten();
    let a_mano = s.musica.senaladas.tiene(&a.clave);
    let foto = caratula_de(s, l, a, lado, l.tk.r_card)
        .border(1.0, l.tk.line[1])
        .children(avance.as_ref().map(|(parte, _)| {
            el().pin(Some(8.0), None, Some(8.0), Some(8.0))
                .h(4.0)
                .radius(2.0)
                .fill(rune::Color::BLACK.alpha(0.35))
                .child(
                    el().h_full()
                        .w_frac(*parte)
                        .radius(2.0)
                        .fill(l.tk.accent_fill),
                )
        }))
        .child(
            row()
                .pin(
                    None,
                    None,
                    Some(8.0),
                    Some(if a.libro { 18.0 } else { 8.0 }),
                )
                .group_opacity(0.0, 1.0)
                .gap(6.0)
                .children(a_mano.then(|| gustar(s, l, a, &nombre).mount_whole()))
                .child(
                    IconButton::new(&icons::SEGUIR)
                        .variant(IconButtonVariant::Ghost)
                        .size_px(portadas::BOTON, portadas::BOTON)
                        .dice_corto(t!("Escuchar"), tf!("Escuchar {nombre}"))
                        .on_press(move |s: &mut State| listas::tocar_todo(s, &tocar, false))
                        .build(&l.k)
                        .radius(portadas::BOTON / 2.0)
                        .key("escuchar-disco")
                        .hover_group()
                        // De puntos, como en la Biblioteca: tapa el icono del botón, que está siempre para quien va con el
                        // teclado o de oído.
                        .children(a_mano.then(|| {
                            portadas::boton(l, &de_un_disco(a), portadas::Signo::Ver).mount_whole()
                        })),
                ),
        );
    let debajo = match &avance {
        Some((_, dicho)) => dicho.clone(),
        None if a.libro => formato::duracion(a.dura as u64),
        None => a.artista.clone(),
    };
    col()
        .key(format!("disco-{}", a.clave))
        .role("listitem")
        .label(crate::idioma::dicho(leido.join(". ")))
        .w(lado)
        .gap(8.0)
        // Sin esto, su «Escuchar» no llegaba a verse.
        .hover_group()
        .on_hover_change({
            let suya = a.clave.clone();
            move |s: &mut State, dentro, tx: &mut Tx| {
                if !dentro || !s.musica.senaladas.entra(&suya) {
                    tx.live_only();
                }
            }
        })
        .radius(l.tk.r_card)
        .focusable(true)
        .focus_ring(2.0, 3.0, l.tk.accent)
        .press_scale(0.985)
        // Su corazón solo sale al señalarlo: para quien no lo señala está en el rotor de acciones. «Escuchar» es un botón.
        .a11y_action("gustar", a_favoritos(gusta(s, a)), {
            let canciones = a.canciones.clone();
            move |s: &mut State, _: &mut Tx| musica::alternar_favoritas(s, &canciones)
        })
        .on_press(move |s: &mut State| listas::abrir(s, abrir.clone()))
        .on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            // Espacio lo pone a sonar sin entrar, y la tecla de menú abre el suyo.
            if ev.key == Key::Text(" ".into()) {
                // A mitad de un nombre es del nombre.
                if crate::biblioteca::tecleando(s) {
                    return teclear(s, ev, tx);
                }
                listas::tocar_todo(s, &con_teclado, false);
                return true;
            }
            super::es_tecla_de_menu(ev) && {
                abrir_menu(s, &DeMusica::Todo(con_teclado.clone()), con_el_foco(tx), tx);
                true
            }
        })
        .on_secondary_press(move |s: &mut State, donde, tx| {
            abrir_menu(s, &DeMusica::Todo(menu.clone()), donde, tx);
        })
        .child(foto)
        .child(
            col()
                .w_full()
                .gap(1.0)
                .child(
                    text(a.titulo.clone())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .truncate_middle(),
                )
                .children(a.libro.then(|| {
                    text(a.debajo_del_titulo())
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[1])
                        .truncate()
                }))
                .child(
                    text(debajo)
                        .font(l.k.ty.text_small)
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[1])
                        .truncate(),
                ),
        )
}

/// Cuánto se lleva oído de un libro, y lo que falta dicho.
/// ¿Están todas en Favoritos?
fn gusta(s: &State, a: &Album) -> bool {
    let mut suyas = a.canciones.iter().filter_map(|i| s.musica.fichas.get(*i));
    suyas.all(|c| c.oida.favorita)
}

fn a_favoritos(ya: bool) -> &'static str {
    if ya {
        t!("Quitar de Favoritos")
    } else {
        t!("Añadir a Favoritos")
    }
}

/// Todas las de un disco a Favoritos, o fuera de ellos, con un clic al señalarlo.
fn gustar(s: &State, l: &Lienzo, a: &Album, nombre: &str) -> El {
    let ya = gusta(s, a);
    let que = a_favoritos(ya);
    let (icono, signo) = if ya {
        (&icons::lleno::FAVORITO, portadas::Signo::CorazonLleno)
    } else {
        (&icons::FAVORITO, portadas::Signo::Corazon)
    };
    let canciones = a.canciones.clone();
    IconButton::new(icono)
        .variant(IconButtonVariant::Ghost)
        .size_px(portadas::BOTON, portadas::BOTON)
        .dice_corto(que, format!("{que}: {nombre}"))
        .on_press(move |s: &mut State| musica::alternar_favoritas(s, &canciones))
        .build(&l.k)
        .radius(portadas::BOTON / 2.0)
        .key("gustar-disco")
        .hover_group()
        .child(portadas::boton(l, &de_un_disco(a), signo))
        // Con el teclado y con VoiceOver está en su menú.
        .focusable(false)
        .a11y_hidden()
}

fn avance(s: &State, a: &Album) -> Option<(f32, String)> {
    let empezado = a
        .canciones
        .iter()
        .any(|i| s.musica.fichas.get(*i).is_some_and(|c| c.oida.ultima > 0));
    if !empezado || a.dura <= 0.0 {
        return None;
    }
    let va = listas::por_donde_iba(s, &a.canciones);
    let antes: f64 = a.canciones[..va]
        .iter()
        .filter_map(|i| s.musica.indice.dicho.get(*i))
        .map(|d| d.dura)
        .sum();
    let dentro = a
        .canciones
        .get(va)
        .and_then(|i| s.musica.fichas.get(*i))
        .map_or(0.0, |c| c.oida.segundo);
    let oido = antes + dentro;
    if oido < 1.0 {
        return Some((1.0, t!("Terminado").to_owned()));
    }
    let falta = formato::duracion((a.dura - oido).max(0.0) as u64);
    Some(((oido / a.dura) as f32, tf!("Quedan {falta}")))
}

// ---------------------------------------------------------------------------------------------------------------
// Artistas, géneros y listas

/// La clave de lo que se desliza.
fn lista_de(junta: Junta) -> &'static str {
    match junta {
        Junta::Artistas => "lista-artistas",
        Junta::Generos => "lista-generos",
        Junta::Decadas => "lista-decadas",
        Junta::Compositores => "lista-compositores",
    }
}

/// Los montones que casan con lo escrito.
fn grupos_que_van(indice: &Indice, junta: Junta, palabras: &[String]) -> Vec<usize> {
    let todos = junta.grupos(indice);
    let casa = |g: &Grupo| {
        let nombre = formato::llano(&g.nombre);
        palabras.iter().all(|p| nombre.contains(p.as_str()))
    };
    let van = todos.iter().enumerate().filter(|(_, g)| casa(g));
    van.map(|(i, _)| i).collect()
}

fn grupos(s: &State, l: &Lienzo, junta: Junta) -> El {
    let indice = s.musica.indice.clone();
    let palabras = listas::palabras(s);
    let van = grupos_que_van(&indice, junta, &palabras);
    if van.is_empty() {
        return nada_casa(s, l);
    }
    let lienzo = l.clone();
    let cuantos = van.len();
    let (van, claves) = (Rc::new(van), indice.clone());
    let suyos = Rc::clone(&van);
    deslizar_filas(l, lista_de(junta)).child(una_parada(
        col()
            .w_full()
            .max_w(ANCHO + 2.0 * SALE)
            .role("list")
            .label(crate::idioma::dicho(junta.titulo()))
            .growth(GrowthSpec::default())
            .virtual_rows(
                van.len(),
                l.k.text_size(FILA_ALTA),
                move |_: &State, i| {
                    let todos = junta.grupos(&claves);
                    let g = van.get(i).and_then(|i| todos.get(*i));
                    format!("grupo-{}", g.map_or("", |g| g.nombre.as_str())).into()
                },
                move |s: &State, i| {
                    let todos = junta.grupos(&s.musica.indice);
                    match suyos.get(i).and_then(|i| todos.get(*i)) {
                        Some(g) => {
                            let activa = es_la_fila(s, "grupos", i, cuantos);
                            grupo(s, &lienzo, g, junta, activa)
                        }
                        None => el(),
                    }
                },
            ),
        "grupos",
    ))
}

fn grupo(s: &State, l: &Lienzo, g: &Grupo, junta: Junta, activa: bool) -> El {
    let nombre = g.nombre.clone();
    let que = match junta {
        Junta::Artistas => Abierta::Artista(nombre),
        Junta::Generos => Abierta::Genero(nombre),
        Junta::Decadas => Abierta::Decada(nombre),
        Junta::Compositores => Abierta::Compositor(nombre),
    };
    let album = g
        .albumes
        .first()
        .and_then(|i| s.musica.indice.albumes.get(*i));
    let lado = 44.0;
    let foto = album.map(|a| {
        // Una persona, en redondo; un género, como un disco.
        let radio = if junta.de_personas() { lado / 2.0 } else { 8.0 };
        caratula_de(s, l, a, lado, radio)
    });
    renglon(
        l,
        que,
        foto,
        g.nombre.clone(),
        format!(
            "{} · {}",
            cuantas(g.albumes.len(), t!("disco"), t!("discos")),
            cuantas(g.canciones.len(), t!("canción"), t!("canciones"))
        ),
        Some(activa),
    )
}

/// Una fila que se abre: su imagen, su nombre y qué lleva. `activa`, si va en una lista que es una sola parada.
fn renglon(
    l: &Lienzo,
    que: Abierta,
    foto: Option<El>,
    nombre: String,
    lleva: String,
    activa: Option<bool>,
) -> El {
    let (abrir, tocar, menu, con_teclado) = (que.clone(), que.clone(), que.clone(), que.clone());
    let abre = move |s: &mut State| listas::abrir(s, abrir.clone());
    let dicho = format!("{nombre}, {lleva}");
    let escuchar = IconButton::new(&icons::SEGUIR)
        .variant(IconButtonVariant::Ghost)
        .dice_corto(t!("Escuchar"), tf!("Escuchar {nombre}"))
        .on_press(move |s: &mut State| listas::tocar_todo(s, &tocar, false))
        .build(&l.k)
        .key("escuchar-grupo");
    row()
        .key(format!("renglon-{que:?}"))
        .role("listitem")
        .label(crate::idioma::dicho(nombre.clone()))
        .w_full()
        .h(l.k.text_size(FILA_ALTA))
        .px(10.0)
        .gap(14.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .focusable(false)
        .hover_fill(l.tk.fill[1])
        .on_press(abre.clone())
        .on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            super::es_tecla_de_menu(ev) && {
                abrir_menu(s, &DeMusica::Todo(con_teclado.clone()), con_el_foco(tx), tx);
                true
            }
        })
        .on_secondary_press(move |s: &mut State, donde, tx| {
            abrir_menu(s, &DeMusica::Todo(menu.clone()), donde, tx);
        })
        .children(foto)
        .child(
            col()
                .key("abrir-grupo")
                .role("button")
                .label(crate::idioma::dicho(dicho))
                .focus_ring(2.0, 4.0, l.tk.accent)
                .radius(l.tk.r_chip)
                // Aquí y no más arriba: las letras se las quedaría Rune, que en una lista va por la primera que casa y no
                // sabe de tildes. El espacio, a mitad de un nombre, es del nombre; si no, lo abre.
                .on_key(teclear)
                .on_press(abre)
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(nombre.clone())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .truncate_middle(),
                )
                .child(
                    text(lleva)
                        .font(l.k.ty.text_small)
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[1])
                        .truncate(),
                ),
        )
        .child(match activa {
            Some(activa) => de_la_fila(escuchar, activa),
            None => escuchar,
        })
}

/// El de una lista: por lo que lleva, si se hace sola.
fn icono_de_lista(l: &Lienzo, reglas: Option<&Reglas>) -> El {
    let dibujo = match reglas {
        None => &icons::LISTA,
        Some(r) if r.favoritas => &icons::lleno::FAVORITO,
        Some(r) if r.sin_oir => &icons::MUSICA,
        Some(r) if r.orden == PorQue::MasOidas => &icons::REPETIR,
        Some(_) => &icons::RELOJ,
    };
    el().size(44.0, 44.0)
        .radius(8.0)
        .center()
        .fill(l.tk.fill[1])
        .a11y_hidden()
        .child(icon(dibujo, 20.0).color(l.tk.accent))
}

fn todas_las_listas(s: &State, l: &Lienzo) -> El {
    let m = &s.musica;
    let palabras = listas::palabras(s);
    let casa = |nombre: &str| {
        let nombre = formato::llano(nombre);
        palabras.iter().all(|p| nombre.contains(p.as_str()))
    };
    let titulo = |que: &str| {
        text(que.to_owned())
            .role("heading")
            .font(l.k.ty.text_small_medium)
            .color(l.tk.tinta[1])
            .px(10.0)
            .pt(14.0)
            .pb(4.0)
    };
    let mut cuerpo = col().w_full().max_w(ANCHO + 2.0 * SALE).child(
        row()
            .w_full()
            // A la altura de los títulos y de las filas de debajo.
            .px(10.0)
            .gap(8.0)
            .pb(4.0)
            .flex_wrap()
            .child(
                Button::new(t!("Nueva lista"))
                    .icon(&icons::MAS)
                    .on_press(|s: &mut State| listas::escribir(s, Lista::default()))
                    .build(&l.k)
                    .key("nueva-lista"),
            )
            .child(
                Button::new(t!("Nueva lista que se hace sola"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| {
                        listas::escribir(
                            s,
                            Lista {
                                reglas: Some(Reglas {
                                    tope: 100,
                                    ..Reglas::default()
                                }),
                                ..Lista::default()
                            },
                        );
                    })
                    .build(&l.k)
                    .key("nueva-lista-sola"),
            )
            .child(
                Button::new(t!("Traer listas (.m3u, .pls, .xspf o Apple Music)"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|_: &mut State, tx: &mut Tx| listas::importar(tx))
                    .build(&l.k)
                    .key("importar-m3u"),
            )
            .children(m.vista.borrada.as_ref().map(|b| {
                Button::new(crate::idioma::dicho(tf!("Recuperar «{}»", b.nombre)))
                    .icon(&icons::DESHACER)
                    .variant(ButtonVariant::Ghost)
                    .on_press(listas::recuperar)
                    .build(&l.k)
                    .key("recuperar-lista")
            })),
    );
    let suyas: Vec<&Lista> = m.listas.iter().filter(|x| casa(&x.nombre)).collect();
    if !suyas.is_empty() {
        cuerpo = cuerpo.child(titulo(t!("Tus listas")));
    }
    for x in suyas {
        let que = Abierta::Lista(x.id);
        let suyas = listas::canciones_de(s, &que);
        let n = suyas.len();
        // Qué suena en ella, como en Artistas y en Géneros.
        let foto = suyas
            .first()
            .and_then(|i| m.indice.album_de(*i))
            .map_or_else(
                || icono_de_lista(l, x.reglas.as_ref()),
                |a| caratula_de(s, l, a, 44.0, 8.0).a11y_hidden(),
            );
        let lleva = if x.reglas.is_some() {
            tf!(
                "Se hace sola · {}",
                cuantas(n, t!("canción"), t!("canciones"))
            )
        } else {
            let faltan = x.rutas.len().saturating_sub(n);
            match faltan {
                0 => cuantas(n, t!("canción"), t!("canciones")),
                1 => tf!(
                    "{} · 1 que ahora no está",
                    cuantas(n, t!("canción"), t!("canciones"))
                ),
                f => tf!(
                    "{} · {f} que ahora no están",
                    cuantas(n, t!("canción"), t!("canciones"))
                ),
            }
        };
        cuerpo = cuerpo.child(renglon(l, que, Some(foto), x.nombre.clone(), lleva, None));
    }
    cuerpo = cuerpo.child(titulo(t!("Siempre al día")));
    for (i, (nombre, de_que, reglas)) in SOLAS.iter().enumerate() {
        let (nombre, de_que) = (
            &undaload_idioma::texto(nombre),
            &undaload_idioma::texto(de_que),
        );
        if !casa(nombre) {
            continue;
        }
        let que = Abierta::Sola(i);
        let n = listas::canciones_de(s, &que).len();
        cuerpo = cuerpo.child(renglon(
            l,
            que,
            Some(icono_de_lista(l, Some(reglas))),
            (*nombre).to_owned(),
            format!("{de_que} · {}", cuantas(n, t!("canción"), t!("canciones"))),
            None,
        ));
    }
    deslizar_filas(l, "todas-las-listas").child(cuerpo)
}

// ---------------------------------------------------------------------------------------------------------------
// Lo abierto

fn dentro(s: &State, l: &Lienzo, que: &Abierta) -> El {
    let m = &s.musica;
    let van = listas::canciones_de(s, que);
    let dura: f64 = van
        .iter()
        .filter_map(|i| m.indice.dicho.get(*i))
        .map(|d| d.dura)
        .sum();
    let album = match que {
        Abierta::Album(clave) => m.indice.album(clave),
        _ => None,
    };
    let (titulo, debajo) = match (que, album) {
        (_, Some(a)) => {
            let datos = [
                Some(a.debajo_del_titulo()),
                a.ano.map(|n| n.to_string()),
                Some(a.genero.clone()).filter(|g| !g.is_empty()),
            ];
            let datos: Vec<String> = datos.into_iter().flatten().collect();
            (a.titulo.clone(), datos.join(" · "))
        }
        (
            Abierta::Artista(n) | Abierta::Genero(n) | Abierta::Decada(n) | Abierta::Compositor(n),
            _,
        ) => (n.clone(), String::new()),
        (Abierta::Lista(id), _) => {
            let suya = m.listas.iter().find(|x| x.id == *id);
            (
                suya.map(|x| x.nombre.clone()).unwrap_or_default(),
                suya.and_then(|x| x.reglas.as_ref())
                    .map(reglas_dichas)
                    .unwrap_or_default(),
            )
        }
        (Abierta::Sola(i), _) => SOLAS
            .get(*i)
            .map(|(n, d, _)| {
                (
                    undaload_idioma::texto(n).to_owned(),
                    undaload_idioma::texto(d).to_owned(),
                )
            })
            .unwrap_or_default(),
        (Abierta::Album(_), None) => (t!("Este disco ya no está").to_owned(), String::new()),
    };
    let lado = if l.compacto { 96.0 } else { 148.0 };
    let foto = album
        .or_else(|| {
            // De un artista o una lista, el disco de su primera canción.
            m.indice.album_de(*van.first()?)
        })
        .map(|a| caratula_de(s, l, a, lado, l.tk.r_card).border(1.0, l.tk.line[1]));
    let sigue = album
        .filter(|a| a.libro)
        .and_then(|a| avance(s, a))
        .map(|(_, dicho)| dicho);
    let (tocar, azar, mas) = (que.clone(), que.clone(), que.clone());
    let cuenta = format!(
        "{} · {}",
        cuantas(van.len(), t!("canción"), t!("canciones")),
        formato::duracion(dura as u64)
    );
    let mut botones = row().pt(8.0).gap(8.0).items_center().flex_wrap().child(
        Button::new(crate::idioma::dicho(if sigue.is_some() {
            t!("Seguir"; "lo que está parado")
        } else {
            t!("Escuchar")
        }))
        .icon(&icons::SEGUIR)
        .skin(principal(&l.k, &l.tk))
        .disabled(van.is_empty())
        .on_press(move |s: &mut State| listas::tocar_todo(s, &tocar, false))
        .build(&l.k)
        .key("escuchar-todo"),
    );
    if !album.is_some_and(|a| a.libro) {
        let al_azar = move |s: &mut State| listas::tocar_todo(s, &azar, true);
        // Junto a la carátula, en estrecho, con su palabra no cabrían los tres en una línea.
        let suyo = if l.compacto {
            boton(&icons::ALEATORIO, t!("Aleatorio"))
                .disabled(van.is_empty())
                .on_press(al_azar)
                .build(&l.k)
        } else {
            Button::new(t!("Aleatorio"))
                .icon(&icons::ALEATORIO)
                .disabled(van.is_empty())
                .on_press(al_azar)
                .build(&l.k)
        };
        botones = botones.child(suyo.key("escuchar-al-azar"));
    }
    botones = botones.child(
        boton(&icons::MAS_OPCIONES, t!("Más opciones"))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                abrir_menu(s, &DeMusica::Todo(mas.clone()), "mas-de-esto", tx);
            })
            .build(&l.k)
            .key("mas-de-esto"),
    );
    let cabeza = row()
        .key("de-que-va")
        .w_full()
        .max_w(ANCHO)
        .gap(if l.compacto { 14.0 } else { 22.0 })
        .items_center()
        .pb(12.0)
        .children(foto)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(titulo)
                        .role("heading")
                        .font(TextStyle::new(if l.compacto { 18.0 } else { 24.0 }, 650.0))
                        .color(l.tk.tinta[0])
                        .wrap_anywhere()
                        .max_lines(2),
                )
                .children((!debajo.is_empty()).then(|| {
                    text(debajo)
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[1])
                        .wrap()
                        .max_lines(2)
                }))
                .child(
                    text(match &sigue {
                        Some(dicho) => format!("{cuenta} · {dicho}"),
                        None => cuenta,
                    })
                    .font(l.k.ty.text_small)
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[1]),
                )
                .child(botones),
        );
    col()
        .key("musica-dentro")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_escape(|s: &mut State, _: &mut Tx| listas::volver(s))
        .child(
            row().w_full().justify_center().px(margen(l)).child(
                col()
                    .w_full()
                    .max_w(ANCHO)
                    .pt(4.0)
                    .items_start()
                    .child(cabeza),
            ),
        )
        .child(canciones(s, l, van, Some(que)))
}

fn reglas_dichas(r: &Reglas) -> String {
    let mut partes = Vec::new();
    if !r.artista.is_empty() {
        partes.push(if undaload_idioma::en_espanol() {
            tf!("de {}", r.artista)
        } else {
            r.artista.clone()
        });
    }
    if !r.genero.is_empty() {
        partes.push(if undaload_idioma::en_espanol() {
            tf!("de {}", r.genero.to_lowercase())
        } else {
            r.genero.clone()
        });
    }
    match (r.desde, r.hasta) {
        (Some(a), Some(b)) => partes.push(tf!("de {a} a {b}")),
        (Some(a), None) => partes.push(tf!("desde {a}")),
        (None, Some(b)) => partes.push(tf!("hasta {b}")),
        (None, None) => {}
    }
    if r.favoritas {
        partes.push(t!("favoritas").to_owned());
    }
    if r.sin_oir {
        partes.push(t!("sin oír").to_owned());
    }
    if r.dias > 0 {
        partes.push(tf!("de los últimos {} días", r.dias));
    }
    let que = if partes.is_empty() {
        t!("Toda tu música").to_owned()
    } else {
        tf!("Canciones {}", partes.join(", "))
    };
    let orden = match r.orden {
        PorQue::Recientes => t!("lo último primero"),
        PorQue::MasOidas => t!("lo que más suena primero"),
        PorQue::Olvidadas => t!("lo que hace más que no suena primero"),
        PorQue::Artista => t!("por artista"),
    };
    format!("{que}, {orden}")
}

// ---------------------------------------------------------------------------------------------------------------
// Canciones

/// Qué es cada columna de la lista entera. Al pulsar una se ordena por ella.
fn cabeceras(s: &State, l: &Lienzo) -> Option<El> {
    let ancho = l.panel - 2.0 * margen(l);
    if ancho < 560.0 || s.musica.indice.canciones.is_empty() {
        return None;
    }
    let puesta = s.musica.vista.orden;
    let una = |nombre: &'static str, columna: Columna| {
        let suya = puesta.filter(|(c, _)| *c == columna);
        row()
            .key(format!("ordenar-canciones-{columna:?}"))
            .role("button")
            .label(crate::idioma::dicho(tf!(
                "Ordenar por {}",
                formato::minuscula(nombre)
            )))
            .checked(suya.is_some())
            .h_full()
            .min_w(0.0)
            .gap(4.0)
            .items_center()
            .on_press(move |s: &mut State| listas::ordenar_por(s, columna))
            .child(
                text(nombre)
                    .font(l.k.ty.text_small_medium)
                    .color(l.tk.tinta[if suya.is_some() { 0 } else { 2 }])
                    .truncate(),
            )
            .children(suya.map(|(_, al_reves)| {
                // Hacia abajo, de la A a la Z.
                let vuelta = if al_reves { -1.0 } else { 1.0 };
                icon(&icons::DESPLEGAR, 11.0)
                    .color(l.tk.tinta[1])
                    .rotate(vuelta * std::f32::consts::FRAC_PI_2)
            }))
    };
    let en = |parte: f32, dentro: El| {
        row()
            .h_full()
            .grow(parte)
            .flex_basis(0.0)
            .min_w(0.0)
            .child(dentro)
    };
    // Los mismos anchos que en [`cancion`]: el corazón, lo que dura y «⋯» miden siempre lo mismo.
    Some(
        row().w_full().justify_center().px(margen(l) - SALE).child(
            row()
                .key("cabeceras-canciones")
                .w_full()
                .max_w(ANCHO + 2.0 * SALE)
                .h(l.k.text_size(28.0))
                .pl(10.0)
                .pr(4.0)
                .gap(12.0)
                .items_center()
                .child(en(1.0, una(t!("Título"), Columna::Titulo)))
                .child(en(0.7, una(t!("Artista"), Columna::Artista)))
                .children((ancho >= 760.0).then(|| en(0.7, una(t!("Disco"), Columna::Disco))))
                // Encima también del corazón: la palabra es más ancha que «2:48».
                .child(
                    una(t!("Duración"), Columna::Dura)
                        .w(BOTON + 12.0 + l.k.text_size(44.0))
                        .justify_end(),
                )
                .child(el().w(BOTON)),
        ),
    )
}

/// Las canciones, una por fila. `de` es lo que se ha abierto; de un disco se ve el número y no el disco.
fn canciones(s: &State, l: &Lienzo, van: Vec<usize>, de: Option<&Abierta>) -> El {
    if van.is_empty() {
        return if de.is_some() {
            mensaje(
                s,
                l,
                t!("Aquí no hay canciones"),
                t!("Cuando las haya, se verán aquí."),
                None,
            )
        } else {
            nada_casa(s, l)
        };
    }
    let lienzo = l.clone();
    let de = de.cloned();
    let van = Rc::new(van);
    let (suyas, claves, recorridas) = (Rc::clone(&van), Rc::clone(&van), Rc::clone(&van));
    // Las de un disco no llevan artista ni disco al lado: más ancha, la duración quedaría muy lejos de su título.
    let ancho_lista = if matches!(de, Some(Abierta::Album(_))) {
        ANCHO.min(960.0)
    } else {
        ANCHO
    };
    let lista = una_parada_que_avisa(
        col()
            .w_full()
            .max_w(ancho_lista + 2.0 * SALE)
            .role("list")
            .label(t!("Canciones"))
            .growth(GrowthSpec::default())
            .virtual_rows(
                van.len(),
                l.k.text_size(FILA),
                // Una lista puede llevar dos veces la misma.
                move |_: &State, i| {
                    listas::clave_de_fila(i, claves.get(i).copied().unwrap_or(0)).into()
                },
                move |s: &State, i| match suyas.get(i) {
                    Some(c) => cancion(s, &lienzo, &suyas, i, *c, de.as_ref()),
                    None => el(),
                },
            ),
        listas::CANCIONES,
        move |s: &mut State, puesto, tx: &mut Tx| {
            if let Some(i) = recorridas.get(puesto) {
                al_lado::seguir_a_la_flecha(s, *i, tx);
            }
        },
    );
    // Empieza donde la cabecera, y no centrada debajo de ella.
    deslizar_filas(l, listas::CANCIONES).child(
        col()
            .w_full()
            .max_w(ANCHO + 2.0 * SALE)
            .items_start()
            .child(lista),
    )
}

fn rutas(s: &State, van: &[usize]) -> Vec<PathBuf> {
    van.iter()
        .filter_map(|i| s.musica.fichas.get(*i))
        .map(|c| c.pieza.ruta.clone())
        .collect()
}

fn cancion(
    s: &State,
    l: &Lienzo,
    van: &Rc<Vec<usize>>,
    puesto: usize,
    i: usize,
    de: Option<&Abierta>,
) -> El {
    let (Some(c), Some(d)) = (s.musica.fichas.get(i), s.musica.indice.dicho.get(i)) else {
        return el();
    };
    let ruta = c.pieza.ruta.clone();
    let suena = musica::suena_esta(s, &ruta);
    let elegida = s.musica.vista.elegidas.contains(&ruta);
    let en_disco = matches!(de, Some(Abierta::Album(_)));
    let sobre = match de {
        Some(Abierta::Lista(id)) => DeMusica::EnLista(*id, puesto, ruta.clone()),
        _ => DeMusica::Canciones(vec![ruta.clone()]),
    };
    let numero = c
        .propio
        .pista
        .as_deref()
        .and_then(|p| p.parse().ok())
        .or(c.e.as_ref().and_then(|e| e.pista));
    let marca = || {
        if !suena {
            return text(numero.map(|n: u32| n.to_string()).unwrap_or_default())
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[1]);
        }
        let como = if musica::sonando(s) {
            &icons::VOLUMEN
        } else {
            &icons::PAUSAR
        };
        icon(como, 15.0).color(l.tk.accent)
    };
    let tocar = {
        let (van, ruta) = (Rc::clone(van), ruta.clone());
        move |s: &mut State| listas::tocar_desde(s, &van, &ruta)
    };
    let con_intro = tocar.clone();
    let elegir = |toque: Toque| {
        let (van, ruta) = (Rc::clone(van), ruta.clone());
        move |s: &mut State, tx: &mut Tx| {
            let orden = rutas(s, &van);
            al_lado::elegir_cancion(s, &ruta, &orden, toque, tx);
            // El teclado va a ella: las flechas siguen desde aquí.
            s.musica.vista.fila = (listas::CANCIONES, puesto);
            tx.focus_when_shown_in(listas::clave_de_fila(puesto, i), "elegir-cancion", false);
        }
    };
    let (sumar, hasta_aqui) = (elegir(Toque::Suma), elegir(Toque::Hasta));
    let mods = |cmd: bool, shift: bool| rune::Mods {
        cmd,
        shift,
        ..rune::Mods::default()
    };
    let (sobre_menu, sobre_tecla, sobre_boton) = (sobre.clone(), sobre.clone(), sobre);
    let clave_mas = format!("mas-{puesto}-{i}");
    let ancla = clave_mas.clone();
    let (favorita, si) = (ruta.clone(), c.oida.favorita);
    let ancho = l.panel - 2.0 * margen(l);
    let mismo_artista = en_disco && {
        let primero = d.artista.as_str();
        van.iter().all(|idx| {
            s.musica
                .indice
                .dicho
                .get(*idx)
                .is_none_or(|x| x.artista == primero)
        })
    };
    let activa = es_la_fila(s, listas::CANCIONES, puesto, van.len());
    let dicho = format!(
        "{}, {}{}",
        d.titulo,
        d.artista,
        if suena { t!(". Suena ahora") } else { "" }
    );
    let mut fila = row()
        .key(listas::clave_de_fila(puesto, i))
        .role("listitem")
        .label(crate::idioma::dicho(d.titulo.clone()))
        .a11y_selected(elegida)
        .w_full()
        .h(l.k.text_size(FILA))
        .pl(10.0)
        .pr(4.0)
        .gap(12.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .focusable(false)
        .on_press(elegir(Toque::Sola))
        .on_press_with(mods(true, false), elegir(Toque::Suma))
        .on_press_with(mods(false, true), elegir(Toque::Hasta))
        .on_double_press(tocar.clone())
        .on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            super::es_tecla_de_menu(ev) && {
                abrir_menu(s, &sobre_tecla, con_el_foco(tx), tx);
                true
            }
        })
        .on_secondary_press(move |s: &mut State, donde, tx| {
            abrir_menu(s, &sobre_menu, donde, tx);
        })
        // Fuera de un disco no llevan número: el hueco solo apartaría su nombre del margen.
        .children(en_disco.then(|| row().w(24.0).justify_center().child(marca())))
        .child(
            col()
                .key("elegir-cancion")
                .role("button")
                .label(crate::idioma::dicho(dicho))
                .focus_ring(2.0, 2.0, l.tk.accent)
                .radius(l.tk.r_chip)
                .on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
                    // Con ⌘ o ⇧, el espacio elige, como el ratón; sin nada, suena.
                    let espacio = ev.key == Key::Text(" ".into()) || ev.is_command(' ');
                    match ev.key {
                        _ if espacio && ev.mods.cmd => sumar(s, tx),
                        _ if espacio && ev.mods.shift => hasta_aqui(s, tx),
                        // A mitad de un nombre es del nombre.
                        _ if espacio && !crate::biblioteca::tecleando(s) => con_intro(s),
                        Key::Enter => con_intro(s),
                        // Las letras, aquí: más arriba se las quedaría Rune.
                        _ => return teclear(s, ev, tx),
                    }
                    true
                })
                .on_press(elegir(Toque::Sola))
                .on_press_with(mods(true, false), elegir(Toque::Suma))
                .on_press_with(mods(false, true), elegir(Toque::Hasta))
                .on_double_press(tocar.clone())
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0)
                .child(
                    text(d.titulo.clone())
                        .font(l.k.ty.ui_medium)
                        .color(if suena { l.tk.accent } else { l.tk.tinta[0] })
                        .truncate_middle(),
                )
                .children(
                    (ancho < 560.0 && !mismo_artista && !d.artista.is_empty()).then(|| {
                        text(d.artista.clone())
                            .font(l.k.ty.text_small)
                            .color(l.tk.tinta[1])
                            .truncate()
                    }),
                ),
        );
    let dato = |que: &str| {
        text(que.to_owned())
            .font(l.k.ty.ui)
            .color(l.tk.tinta[1])
            .truncate()
            .grow(0.7)
            .flex_basis(0.0)
            .min_w(0.0)
    };
    if ancho >= 560.0 && !mismo_artista {
        fila = fila.child(dato(&d.artista));
        if !en_disco && ancho >= 760.0 {
            fila = fila.child(dato(&d.album));
        }
    }
    let clave = listas::clave_de_fila(puesto, i);
    let corazon = de_la_fila(
        IconButton::new(if si {
            &icons::lleno::FAVORITO
        } else {
            &icons::FAVORITO
        })
        .variant(IconButtonVariant::GhostMuted)
        .dice(if si {
            tf!("Quitar {} de favoritas", d.titulo)
        } else {
            tf!("Marcar {} como favorita", d.titulo)
        })
        .pressed(si)
        .on_press(move |s: &mut State| musica::alternar_favorita(s, &favorita))
        .build(&l.k)
        .key("favorita-fila")
        .group_opacity(0.0, 1.0)
        .group_focus_within(clave.clone()),
        activa,
    );
    // Sin señalar la fila es una marca, como en la Biblioteca; al señalarla, el botón.
    let favorita = si.then(|| {
        el().absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .inert()
            .a11y_hidden()
            .child(icon(&icons::lleno::FAVORITO, 12.0).color(l.tk.accent))
            .group_opacity(1.0, 0.0)
            .group_focus_within(clave)
    });
    fila = fila
        .child(el().child(corazon).children(favorita))
        .children((suena && !en_disco).then(marca))
        .child(
            text(if d.dura > 0.0 {
                formato::reloj(d.dura as u64)
            } else {
                String::new()
            })
            .font(l.k.ty.text_small)
            .font_features([(*b"tnum", 1)])
            .color(l.tk.tinta[1])
            .align(rune::Align::End)
            .w(l.k.text_size(44.0)),
        )
        .child(de_la_fila(
            IconButton::new(&icons::MAS_OPCIONES)
                .variant(IconButtonVariant::GhostMuted)
                .dice_corto(t!("Más opciones"), tf!("Más opciones de {}", d.titulo))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    abrir_menu(s, &sobre_boton, &ancla, tx);
                })
                .build(&l.k)
                .key(clave_mas),
            activa,
        ));
    if elegida {
        fila.fill(suave(l))
    } else {
        fila.hover_fill(l.tk.fill[1])
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Menús

/// DeMusica qué se abre un menú de la música.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum DeMusica {
    /// Algo entero: un disco, un artista, una lista.
    Todo(Abierta),
    /// Unas canciones. Si están entre las elegidas, todas las elegidas.
    Canciones(Vec<PathBuf>),
    /// Una canción en su puesto de una lista.
    EnLista(i64, usize, PathBuf),
    /// Un pódcast o una emisora, por su dirección.
    Podcast(String),
}

/// Con qué empieza la línea de cada lista.
const A_UNA_LISTA: &str = "a-una-lista:";

impl DeMusica {
    fn puestos(&self, s: &State) -> Vec<usize> {
        match self {
            Self::Todo(que) => listas::canciones_de(s, que),
            Self::Canciones(suyas) => {
                let elegidas = &s.musica.vista.elegidas;
                let todas = suyas.iter().any(|r| elegidas.contains(r)) && elegidas.len() > 1;
                if todas {
                    // En el orden en que se ven, y no en el de sus nombres.
                    let m = &s.musica;
                    return m
                        .indice
                        .canciones
                        .iter()
                        .chain(m.indice.libros.iter().flat_map(|a| &a.canciones))
                        .copied()
                        .filter(|i| elegidas.contains(&m.fichas[*i].pieza.ruta))
                        .collect();
                }
                suyas.iter().filter_map(|r| s.musica.indice.en(r)).collect()
            }
            Self::EnLista(_, _, ruta) => s.musica.indice.en(ruta).into_iter().collect(),
            Self::Podcast(_) => Vec::new(),
        }
    }

    fn es_libro(s: &State, puestos: &[usize]) -> bool {
        puestos
            .first()
            .and_then(|i| s.musica.indice.dicho.get(*i))
            .is_some_and(|d| d.libro)
    }

    /// Cómo se llama, qué es, lo que se le puede hacer por ser música, y qué archivos son.
    pub(crate) fn lleva(&self, s: &State) -> (String, String, Vec<Linea>, Vec<i64>) {
        if let Self::Podcast(url) = self {
            let suyo = super::podcast::seguido(s, url);
            let que_es = match suyo {
                Some(x) if x.radio => t!("Emisora").to_owned(),
                Some(x) => x.autor.clone().unwrap_or_else(|| t!("Pódcast").to_owned()),
                None => String::new(),
            };
            let lineas = vec![
                Linea::nueva(
                    "ver",
                    if suyo.is_some_and(|x| x.radio) {
                        t!("Escuchar")
                    } else {
                        t!("Escuchar lo último")
                    },
                ),
                Linea::nueva("copiar-enlace", t!("Copiar el enlace")),
                Linea::nueva("dejar", t!("Dejar de seguir")),
            ];
            return (self.nombre(s), que_es, lineas, Vec::new());
        }
        let puestos = self.puestos(s);
        let ids: Vec<i64> = puestos
            .iter()
            .filter_map(|i| s.musica.fichas.get(*i))
            .map(|c| c.pieza.id)
            .collect();
        let mut lineas = Vec::new();
        if !puestos.is_empty() {
            lineas.push(Linea::nueva("ver", t!("Escuchar")));
            lineas.push(Linea::nueva("continuacion", t!("Poner a continuación")));
            lineas.push(Linea::nueva("al-final", t!("Añadir al final de la cola")));
            let normales = s.musica.listas.iter().filter(|x| x.reglas.is_none());
            let mut a_una = Linea::nueva("a-una-lista", t!("Añadir a una lista"));
            a_una.dentro = Some(Hoja::con_grupos(vec![
                vec![
                    Linea::nueva(format!("{A_UNA_LISTA}nueva"), t!("Lista nueva…"))
                        .icono(&icons::MAS),
                ],
                normales
                    .map(|x| Linea::nueva(format!("{A_UNA_LISTA}{}", x.id), &x.nombre))
                    .collect(),
            ]));
            lineas.push(a_una);
            lineas.push(Linea::nueva(
                "etiquetas-musica",
                if puestos.len() == 1 {
                    t!("Cambiar sus datos…")
                } else {
                    t!("Cambiar los datos de todas…")
                },
            ));
            lineas.push(Linea::nueva(
                "libro",
                if Self::es_libro(s, &puestos) {
                    t!("No es un audiolibro")
                } else {
                    t!("Es un audiolibro")
                },
            ));
            lineas.push(Linea::nueva("exportar", t!("Guardar como lista (.m3u)…")));
        }
        match self {
            Self::EnLista(id, puesto, _) => {
                let suya = s.musica.listas.iter().find(|x| x.id == *id);
                if let Some(x) = suya.filter(|x| x.reglas.is_none()) {
                    if *puesto > 0 {
                        lineas.push(Linea::nueva("subir", t!("Subir"; "mover en una lista")));
                    }
                    if puesto + 1 < listas::las_que_se_ven(s, x).len() {
                        lineas.push(Linea::nueva(
                            "bajar-puesto",
                            t!("Bajar"; "mover en una lista"),
                        ));
                    }
                    lineas.push(Linea::nueva("sacar", t!("Quitar de la lista")));
                }
            }
            Self::Todo(Abierta::Lista(_)) => {
                lineas.push(Linea::nueva("nombre", t!("Cambiar la lista…")));
                lineas.push(Linea::nueva("borrar", t!("Borrar la lista")));
            }
            _ => {}
        }
        let cuenta = cuantas(puestos.len(), t!("canción"), t!("canciones"));
        let (titulo, que_es) = match (self, puestos.as_slice()) {
            (Self::Canciones(_) | Self::EnLista(..), [una]) => {
                let d = s.musica.indice.dicho.get(*una);
                d.map(|d| (d.titulo.clone(), d.artista.clone()))
                    .unwrap_or_default()
            }
            (Self::Canciones(_) | Self::EnLista(..), _) => (cuenta, t!("Música").to_owned()),
            _ => (self.nombre(s), cuenta),
        };
        (titulo, que_es, lineas, ids)
    }

    fn nombre(&self, s: &State) -> String {
        match self {
            Self::Todo(Abierta::Album(c)) => s
                .musica
                .indice
                .album(c)
                .map(|a| a.titulo.clone())
                .unwrap_or_default(),
            Self::Todo(
                Abierta::Artista(n)
                | Abierta::Genero(n)
                | Abierta::Decada(n)
                | Abierta::Compositor(n),
            ) => n.clone(),
            Self::Todo(Abierta::Lista(id)) => s
                .musica
                .listas
                .iter()
                .find(|x| x.id == *id)
                .map(|x| x.nombre.clone())
                .unwrap_or_default(),
            Self::Todo(Abierta::Sola(i)) => SOLAS
                .get(*i)
                .map(|x| undaload_idioma::texto(x.0).to_owned())
                .unwrap_or_default(),
            Self::Canciones(_) | Self::EnLista(..) => t!("Canciones").to_owned(),
            Self::Podcast(url) => super::podcast::seguido(s, url)
                .map(|x| x.titulo.clone())
                .unwrap_or_default(),
        }
    }

    /// Hace una de las suyas. Dice si lo era.
    pub(crate) fn hacer(&self, s: &mut State, orden: &str, tx: &mut Tx) -> bool {
        if let Self::Podcast(url) = self {
            match orden {
                "ver" => musica::podcast::escuchar(s, url),
                "copiar-enlace" => {
                    crate::explorar::copiar(s, t!("Enlace"), url.clone(), tx);
                }
                "dejar" => musica::podcast::quitar(s, url),
                _ => {}
            }
            return true;
        }
        let puestos = self.puestos(s);
        let suyas = rutas(s, &puestos);
        if let Some(lista) = orden.strip_prefix(A_UNA_LISTA) {
            match lista.parse() {
                Ok(id) => listas::anadir_a(s, id, &suyas),
                Err(_) => listas::escribir(
                    s,
                    Lista {
                        rutas: suyas,
                        ..Lista::default()
                    },
                ),
            }
            return true;
        }
        match (orden, self) {
            ("ver", Self::Todo(que)) => listas::tocar_todo(s, que, false),
            ("ver", _) => {
                let temas = listas::temas(s, &puestos);
                musica::tocar(s, temas, 0);
            }
            ("continuacion" | "al-final", _) => {
                let temas = listas::temas(s, &puestos);
                musica::encolar(s, temas, orden == "al-final");
            }
            ("etiquetas-musica", _) => etiquetar::editar(s, &suyas),
            ("libro", _) => {
                let libro = Self::es_libro(s, &puestos);
                musica::marcar_libro(s, &suyas, !libro);
            }
            ("exportar", _) => {
                let nombre = self.nombre(s);
                listas::exportar(s, &nombre, &puestos, tx);
            }
            ("borrar", Self::Todo(Abierta::Lista(id))) => listas::borrar(s, *id),
            ("nombre", Self::Todo(Abierta::Lista(id))) => {
                if let Some(x) = s.musica.listas.iter().find(|x| x.id == *id).cloned() {
                    listas::escribir(s, x);
                }
            }
            ("subir", Self::EnLista(id, puesto, _)) => listas::mover_en(s, *id, *puesto, -1),
            ("bajar-puesto", Self::EnLista(id, puesto, _)) => listas::mover_en(s, *id, *puesto, 1),
            ("sacar", Self::EnLista(id, puesto, ruta)) => listas::quitar_de(s, *id, ruta, *puesto),
            _ => return false,
        }
        true
    }
}

/// Junto a lo que tiene el foco.
fn con_el_foco(tx: &Tx) -> PopupAnchor {
    PopupAnchor::Key(tx.focused().unwrap_or("musica").to_owned())
}

/// El mismo menú con el botón derecho, el de los tres puntos y el teclado.
pub(super) fn abrir_menu(
    s: &mut State,
    sobre: &DeMusica,
    donde: impl Into<PopupAnchor>,
    tx: &mut Tx,
) {
    menus::abrir(s, menus::Sobre::Musica(sobre.clone()), donde, tx);
}

// ---------------------------------------------------------------------------------------------------------------
// Escribir una lista

fn escribir_lista(s: &State, l: &Lienzo) -> Option<El> {
    let e = s.musica.vista.escribiendo.as_ref()?;
    let l = &l.en_vidrio();
    let titulo = match (e.id, &e.reglas) {
        (0, None) => t!("Lista nueva"),
        (0, Some(_)) => t!("Lista que se hace sola"),
        _ => t!("Cambiar la lista"),
    };
    let mut cuerpo = col().w_full().gap(14.0).child(super::campo(
        l,
        t!("Nombre"),
        "nombre-de-lista",
        &e.nombre,
        |e| &mut e.nombre,
    ));
    if let Some(r) = &e.reglas {
        cuerpo = cuerpo
            .child(super::campo(
                l,
                t!("Artista"),
                "regla-artista",
                &e.artista,
                |e| &mut e.artista,
            ))
            .child(super::campo(
                l,
                t!("Género"),
                "regla-genero",
                &e.genero,
                |e| &mut e.genero,
            ))
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .child(super::campo(
                        l,
                        t!("Desde el año"),
                        "regla-desde",
                        &e.desde,
                        |e| &mut e.desde,
                    ))
                    .child(super::campo(
                        l,
                        t!("Hasta el año"),
                        "regla-hasta",
                        &e.hasta,
                        |e| &mut e.hasta,
                    )),
            )
            .child(
                row()
                    .w_full()
                    .gap(6.0)
                    .flex_wrap()
                    .child(ficha(
                        l,
                        t!("Solo favoritas"),
                        r.favoritas,
                        |s: &mut State| {
                            regla(s, |r| r.favoritas = !r.favoritas);
                        },
                    ))
                    .child(ficha(l, t!("Sin oír"), r.sin_oir, |s: &mut State| {
                        regla(s, |r| r.sin_oir = !r.sin_oir);
                    }))
                    .child(ficha(
                        l,
                        t!("Del último mes"),
                        r.dias == 30,
                        |s: &mut State| {
                            regla(s, |r| r.dias = if r.dias == 30 { 0 } else { 30 });
                        },
                    )),
            )
            .child(
                row()
                    .key("orden-de-la-lista")
                    .role("group")
                    .label(t!("En qué orden"))
                    .w_full()
                    .gap(6.0)
                    .flex_wrap()
                    .children(
                        [
                            (PorQue::Recientes, t!("Lo último")),
                            (PorQue::MasOidas, t!("Lo más oído")),
                            (PorQue::Olvidadas, t!("Lo olvidado")),
                            (PorQue::Artista, t!("Por artista")),
                        ]
                        .map(|(orden, nombre)| {
                            ficha(l, nombre, r.orden == orden, move |s: &mut State| {
                                regla(s, |r| r.orden = orden);
                            })
                        }),
                    ),
            );
        // Se ve lo que lleva antes de guardarla.
        let n = e
            .reglas()
            .map(|r| {
                s.musica
                    .indice
                    .segun(&s.musica.fichas, &r, musica::ahora_unix())
                    .len()
            })
            .unwrap_or_default();
        cuerpo = cuerpo.child(
            text(tf!(
                "Ahora lleva {}",
                cuantas(n, t!("canción"), t!("canciones"))
            ))
            .live_region(rune::LiveRegion::Polite)
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1]),
        );
    } else if !e.rutas.is_empty() {
        cuerpo = cuerpo.child(
            text(tf!(
                "Con {}",
                cuantas(e.rutas.len(), t!("canción"), t!("canciones"))
            ))
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1]),
        );
    }
    let dejarlo = |s: &mut State| s.musica.vista.escribiendo = None;
    let escrito = [&e.nombre, &e.artista, &e.genero, &e.desde, &e.hasta]
        .iter()
        .any(|t| t.has_history());
    let pie = dialogos::pie(
        l,
        vec![
            Button::new(t!("Cancelar"))
                .variant(ButtonVariant::Ghost)
                .on_press(dejarlo)
                .build(&l.k)
                .key("cancelar-lista"),
        ],
        Button::new(t!("Guardar"))
            .skin(principal(&l.k, &l.tk))
            .on_press(listas::guardar_escrita)
            .build(&l.k)
            .key("guardar-lista"),
    );
    Some(super::en_medio(dialogos::suelto(
        l,
        "cuadro-lista",
        None,
        titulo.to_owned(),
        [cuerpo, pie],
        (dejarlo, escrito),
    )))
}

fn regla(s: &mut State, cambio: impl FnOnce(&mut Reglas)) {
    if let Some(r) = s
        .musica
        .vista
        .escribiendo
        .as_mut()
        .and_then(|e| e.reglas.as_mut())
    {
        cambio(r);
    }
}
