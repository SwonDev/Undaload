//! Lo comprado en itch.io, dentro de la Biblioteca: portadas con cómo está la copia de cada cosa, la ficha con
//! sus archivos y los cuadros para entrar y para elegir qué se guarda.

use std::borrow::Cow;

use crate::idioma::text;
use rune::{El, LiveRegion, ScrollSpec, TextStyle, Tx, col, el, icon, row};
use rune_kit::{
    Button, ButtonVariant, Checkbox, ControlSize, IconButton, IconButtonVariant, Skeleton,
    TextInput,
};
use undaload_sources::Category;
use undaload_sources::compras::{Archivo, Compra, Fallo, Para, Tipo};
use undaload_sources::cuentas::Sitio;

use super::{PLACA, casilla_de, ficha_pulsable, placa};
use crate::biblioteca;
use crate::caratulas;
use crate::compras::guardar::{self, Estado, Salud};
use crate::compras::{self, Cuadro, Filtro, Mal, entrar};
use crate::cuentas;
use crate::descarga::Que;
use crate::estampas;
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::state::{Pantalla, State};
use crate::vista::bloques::{bloque, par, superficie};
use crate::vista::dialogos::{Partes, botones};
use crate::vista::marea::olita;
use crate::vista::piezas::{
    DIANA, Desliza, Dice as _, ancho_panel, avance_largo, ayuda, barra_de_ficha, con_ficha, dato,
    estado, ficha_con_barra, letra_grande, linea, margen, paso_de_la_ficha, percance, principal,
    tarda, vacio,
};
use crate::vista::portadas;
use crate::vista::recogida::Lista;
use crate::vista::resultados::DOS_COLUMNAS;
use crate::vista::{CABECERA, Lienzo};

/// Clave de lo que se desplaza.
const LISTA: &str = "compras-lista";
const HUECO: f32 = 18.0;
/// Lo que mide como poco una portada, y lo que lleva debajo.
const MINIMA: f32 = 176.0;
const PIE: f32 = 50.0;
/// Las de itch.io miden 315 × 250.
const PROPORCION: f32 = 250.0 / 315.0;

/// ¿No caben los botones al lado del título? Con la letra grande y poco sitio, o con la ficha al lado.
fn apretado(l: &Lienzo) -> bool {
    if letra_grande(l) {
        l.panel < 760.0
    } else {
        !l.compacto && l.panel < 620.0
    }
}

/// ¿Se está pidiendo la lista por primera vez? Aún no hay nada que enseñar ni se sabe si lo habrá.
fn llegando(s: &State) -> bool {
    let c = &s.compras;
    c.registro.lista.is_empty()
        && c.registro.leida.is_none()
        && c.fallo.is_none()
        && compras::dentro(s)
}

/// ¿Se ve la ficha en lugar de la lista?
pub(super) fn solo_ficha(s: &State, l: &Lienzo) -> bool {
    s.compras.abierta.is_some() && l.ancho < DOS_COLUMNAS
}

pub(super) fn pantalla(s: &State, l: &Lienzo) -> El {
    let primero = s
        .compras
        .abierta
        .and_then(|j| que_hacer(s, s.compras.de(j)?));
    if solo_ficha(s, l)
        && let Some(ficha) = ficha(s, l, l.ancho, primero.as_ref())
    {
        return ficha;
    }
    let suya = (l.ancho >= DOS_COLUMNAS)
        .then(|| ficha(s, l, s.ancho_detalle, primero.as_ref()))
        .flatten();
    paso_de_la_ficha(s, suya.is_some());
    s.recogida.que_corra();
    let con_algo = compras::hay(s) && !s.compras.registro.lista.is_empty();
    // Con la ficha al lado, a lo de arriba le queda menos sitio.
    let estrecho = &Lienzo {
        panel: l.panel - suya.as_ref().map_or(0.0, |_| s.ancho_detalle),
        ..l.clone()
    };
    let lista = col()
        .key("compras")
        .w_full()
        .h_full()
        // Con una ficha abierta, la acción principal es la suya.
        .child(
            s.recogida
                .fija(cabecera(s, estrecho, con_algo, primero.is_none())),
        )
        .children(l.compacto.then(|| super::lateral::tira(s, l)))
        .children(con_algo.then(|| s.recogida.fija(filtros(s, estrecho))))
        .children(llegando(s).then(|| huecos_de_filtros(l)))
        .children(sin_leer(s, estrecho))
        .child(
            el().key("compras-cuerpo")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(contenido(s, l)),
        );
    // La ficha empieza arriba, como en toda la app: al lado de la cabecera y no debajo.
    con_ficha(s, l, ancho_panel(s, l), lista, suya)
}

fn cabecera(s: &State, l: &Lienzo, con_algo: bool, manda: bool) -> El {
    let c = &s.compras;
    let volver = (!l.compacto).then(|| {
        IconButton::new(&icons::VOLVER)
            .variant(IconButtonVariant::Ghost)
            .dice(t!("Volver a la Biblioteca"))
            .on_press(|s: &mut State| biblioteca::ir(s, biblioteca::Sitio::Todo))
            .build(&l.k)
            .key("volver-de-compras")
    });
    let cuantas = con_algo.then(|| {
        dato(l, formato::cantidad(compras::a_la_vista(s).len() as u64))
            .key("cuantas-compras")
            .font_features([(*b"tnum", 1)])
            // Cede el título: una cifra a medias dice otra.
            .shrink_by(0.0)
    });
    let mut fila = row()
        .w_full()
        .h(CABECERA)
        .gap(10.0)
        .items_center()
        .window_drag()
        .children(volver)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(10.0)
                .items_baseline()
                .child(
                    text(t!("Tus compras en itch.io"))
                        .key("titulo-compras")
                        .role("heading")
                        .font(l.k.ty.body_medium)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .children(cuantas),
        );
    // Sin lista aún, lo dice la pantalla entera.
    let en_ello = if c.leyendo && con_algo {
        Some(t!("Leyendo tus compras"))
    } else if c.mirando.is_some() {
        Some(t!("Mirando si hay versiones nuevas"))
    } else if c.comprobando {
        Some(t!("Comprobando tus copias"))
    } else {
        None
    };
    if let Some(que) = en_ello {
        fila = fila.child(
            row()
                .key("compras-en-marcha")
                .shrink()
                .gap(8.0)
                .items_center()
                .role("status")
                .label(crate::idioma::dicho(que))
                .child(olita(l))
                .children((!l.compacto).then(|| dato(l, que))),
        );
    }
    let en_su_sitio = |caja: El| caja.key("cabecera-compras").w_full().px(margen(l));
    if !con_algo {
        return en_su_sitio(fila);
    }
    let buscar = (!l.compacto).then(|| {
        let campo = TextInput::new(&c.buscar)
            .label(t!("Buscar en tus compras"))
            .placeholder(ayuda(t!("Filtrar aquí")))
            .width((!apretado(l)).then_some(if l.panel < 760.0 { 130.0 } else { 190.0 }))
            .on_edit(|s: &mut State| &mut s.compras.buscar)
            .build(&l.k);
        crate::vista::campo::de_aqui(s, campo, "buscar-compras", &c.buscar, None)
    });
    let guardar = cuentas::lista(s, Sitio::Itch).then(|| boton_de_guardar(s, l, manda));
    if !apretado(l) {
        return en_su_sitio(fila.children(buscar).children(guardar));
    }
    // Con la ficha al lado, lo que lleva va escrito debajo de los filtros.
    let mas = (!c.registro.copias.is_empty() && letra_grande(l)).then(|| {
        IconButton::new(&icons::MAS_OPCIONES)
            .variant(IconButtonVariant::Ghost)
            .dice(t!("Más opciones"))
            .on_press(|s: &mut State, tx: &mut Tx| {
                menus::abrir(s, Sobre::Compras, "compras-mas", tx);
            })
            .build(&l.k)
            .key("compras-mas")
    });
    let debajo = (buscar.is_some() || guardar.is_some()).then(|| {
        row()
            .w_full()
            .pb(10.0)
            .gap(10.0)
            .items_center()
            .children(buscar.map(|b| el().grow(1.0).flex_basis(0.0).min_w(0.0).child(b)))
            // El buscador se estira; donde no lo hay, el botón.
            .children(guardar.map(|b| if l.compacto { b.grow(1.0) } else { b }))
    });
    en_su_sitio(col().child(fila.children(mas)).children(debajo))
}

/// Lo elegido o, sin nada elegido, todo lo que se ve. `manda` si es lo principal de la pantalla.
fn boton_de_guardar(s: &State, l: &Lienzo, manda: bool) -> El {
    let n = s.compras.elegidas.len();
    let nombre = match n {
        0 => t!("Guardar todas…").to_owned(),
        n => tf!("Guardar {}…", formato::cantidad(n as u64)),
    };
    let mut boton = Button::new(crate::idioma::dicho(nombre)).icon(&icons::DESCARGA);
    if manda {
        boton = boton.skin(principal(&l.k, &l.tk));
    }
    boton
        .on_press(|s: &mut State| {
            let juegos: Vec<u64> = if s.compras.elegidas.is_empty() {
                compras::a_la_vista(s).iter().map(|c| c.juego).collect()
            } else {
                s.compras.elegidas.iter().copied().collect()
            };
            guardar::proponer(s, juegos);
        })
        .build(&l.k)
        .key("guardar-compras")
}

fn filtros(s: &State, l: &Lienzo) -> El {
    let c = &s.compras;
    let fichas = Filtro::TODOS
        .into_iter()
        // Uno que no enseña nada solo se queda si está puesto.
        .filter(|f| *f == Filtro::Todo || c.filtro == *f || compras::cuantas(s, *f) > 0)
        .map(|f| {
            ficha_pulsable(l, f.nombre(), c.filtro == f)
                .key(format!("compras-{}", f.id()))
                .on_press(move |s: &mut State| s.compras.filtro = f)
        });
    // Con la letra grande y poco sitio, van en el «⋯» de arriba.
    let a_la_vista = !c.registro.copias.is_empty() && !(apretado(l) && letra_grande(l));
    let ocupado = c.mirando.is_some() || c.comprobando;
    let acciones = a_la_vista.then(|| {
        row()
            .key("acciones-compras")
            .gap(2.0)
            .items_center()
            .children(cuentas::lista(s, Sitio::Itch).then(|| {
                Button::new(t!("Buscar versiones nuevas"))
                    .icon(&icons::RECARGAR)
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .disabled(ocupado)
                    .on_press(guardar::mirar_nuevas)
                    .build(&l.k)
                    .key("compras-mirar-nuevas")
            }))
            .child(
                Button::new(t!("Comprobar copias"))
                    .icon(&icons::SALUD)
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .disabled(ocupado)
                    .on_press(guardar::comprobar)
                    .build(&l.k)
                    .key("compras-comprobar"),
            )
    });
    let fichas = row()
        .min_w(0.0)
        .gap(6.0)
        .role("group")
        .label(t!("Qué se ve"))
        .deslizar_de_lado()
        .children(fichas);
    let caja = if l.panel < 760.0 {
        // Dentro de una fila: en la columna, crecer sería a lo alto y se quedaría sin él.
        col()
            .items_start()
            .child(row().w_full().child(fichas.grow(1.0)))
            .children(acciones.map(|a| a.ml(-8.0)))
    } else {
        row()
            .items_center()
            .child(fichas.grow(1.0))
            .children(acciones)
    };
    caja.key("filtros-compras")
        .w_full()
        .px(margen(l))
        .pb(10.0)
        .gap(8.0)
}

/// Lo que no ha dejado poner la lista al día. Lo que ya se sabía sigue debajo.
fn sin_leer(s: &State, l: &Lienzo) -> Option<El> {
    if s.compras.registro.lista.is_empty() {
        return None;
    }
    let salida = |nombre: &'static str, hacer: fn(&mut State, &mut Tx)| {
        Button::new(crate::idioma::dicho(nombre))
            .on_press(hacer)
            .build(&l.k)
            .key("compras-arreglo")
    };
    let (dicho, boton) = if !compras::dentro(s) {
        (
            t!("Has salido de itch.io. Aquí sigue lo que guardaste").to_owned(),
            compras::se_ofrece(s).then(|| salida(t!("Entrar en itch.io"), entrar::entrar)),
        )
    } else if s.preferencias.privada {
        (
            t!("Con la búsqueda privada no se usa ninguna cuenta").to_owned(),
            None,
        )
    } else {
        match s.compras.fallo.as_ref()? {
            mal @ Mal::Tienda(Fallo::Fuera) => (
                mal.frase(),
                Some(salida(t!("Entrar otra vez"), entrar::entrar)),
            ),
            mal => (
                mal.frase(),
                Some(salida(t!("Volver a intentarlo"), |s, _| compras::leer(s))),
            ),
        }
    };
    Some(
        el().w_full()
            .px(margen(l))
            .pb(10.0)
            .child(percance(l, "compras-sin-leer", dicho, boton)),
    )
}

fn contenido(s: &State, l: &Lienzo) -> El {
    let c = &s.compras;
    let grande = |nombre: &'static str, hacer: fn(&mut State, &mut Tx)| {
        Button::new(crate::idioma::dicho(nombre))
            .control_size(ControlSize::Large)
            .skin(principal(&l.k, &l.tk))
            .on_press(hacer)
            .build(&l.k)
            .key("compras-principal")
    };
    if c.registro.lista.is_empty() {
        if !compras::dentro(s) {
            return vacio(
                s,
                l,
                t!("Lo que has comprado en itch.io"),
                t!(
                    "Entra con tu cuenta para verlo aquí y guardarlo en tu disco. Se entra en su web, en tu navegador: Undaload no ve tu contraseña."
                ),
                compras::se_ofrece(s).then(|| grande(t!("Entrar en itch.io"), entrar::entrar)),
            );
        }
        if let Some(mal) = &c.fallo {
            let boton = if *mal == Mal::Tienda(Fallo::Fuera) {
                grande(t!("Entrar otra vez"), entrar::entrar)
            } else {
                grande(t!("Volver a intentarlo"), |s, _| compras::leer(s))
            };
            return vacio(
                s,
                l,
                t!("No se ha podido leer lo que has comprado"),
                &format!("{}.", formato::mayuscula(&mal.frase())),
                Some(boton),
            );
        }
        if llegando(s) {
            return por_llegar(s, l);
        }
        return vacio(
            s,
            l,
            t!("Aún no hay nada en tu cuenta"),
            t!(
                "Lo que compres o reclames en itch.io saldrá aquí. De los lotes, lo que ya hayas añadido a tu cuenta."
            ),
            Some(grande(t!("Volver a mirar"), |s, _| compras::leer(s))),
        );
    }
    let juegos: Vec<u64> = compras::a_la_vista(s).iter().map(|c| c.juego).collect();
    if juegos.is_empty() {
        let buscado = c.buscar.text.trim();
        let titulo = if buscado.is_empty() {
            tf!("Nada en «{}»", c.filtro.nombre())
        } else {
            tf!("Nada se llama como «{buscado}»")
        };
        return vacio(
            s,
            l,
            &titulo,
            t!("Prueba con otro filtro o míralo todo."),
            Some(
                Button::new(t!("Ver todo"))
                    .on_press(|s: &mut State| {
                        s.compras.filtro = Filtro::Todo;
                        s.compras.buscar = rune::TextEdit::new("");
                    })
                    .build(&l.k)
                    .key("compras-ver-todo"),
            ),
        );
    }
    rejilla(s, l, juegos)
}

/// Los filtros que saldrán con la lista: sin su sitio guardado, al llegar bajaría todo.
fn huecos_de_filtros(l: &Lienzo) -> El {
    row()
        .key("filtros-por-llegar")
        .w_full()
        .px(margen(l))
        .pb(10.0)
        .gap(6.0)
        .a11y_hidden()
        .children([52.0, 84.0, 96.0].map(|ancho| {
            Skeleton::new()
                .width(l.k.text_size(ancho))
                .height(l.k.text_size(26.0))
                .radius(l.tk.r_ctl)
                .build(&l.k)
        }))
}

/// Las tarjetas que van a llegar, con las medidas que tendrán.
fn por_llegar(s: &State, l: &Lienzo) -> El {
    let (caben, mide, alto) = medidas(s, l);
    let una = |ancho: f32, alto: f32| Skeleton::new().width(ancho).height(alto).build(&l.k);
    col()
        .key("compras-leyendo")
        .role("status")
        .label(t!("Leyendo tus compras"))
        .w_full()
        .h_full()
        .clip_y()
        .px(margen(l))
        .pt(8.0)
        .gap(HUECO)
        .children((0..3).map(|fila| {
            row()
                .shrink_by(0.0)
                .gap(HUECO)
                .children((0..caben).map(move |i| {
                    col()
                        .key(format!("hueco-{fila}-{i}"))
                        .w(mide)
                        .h(alto + PIE)
                        .gap(10.0)
                        .child(
                            Skeleton::new()
                                .width(mide)
                                .height(alto)
                                .radius(l.tk.r_card)
                                .build(&l.k),
                        )
                        .child(una(mide * 0.7, 11.0))
                        .child(una(mide * 0.45, 9.0))
                }))
        }))
        .child(tarda(s, l, t!("Leyendo tus compras")))
}

/// ¿Lleva la ficha al lado?
fn hay_ficha(s: &State, l: &Lienzo) -> bool {
    s.compras.abierta.is_some() && l.ancho >= DOS_COLUMNAS
}

/// El aire de encima de la primera fila y el de debajo de la última.
const ARRIBA: f32 = 8.0;
fn abajo(l: &Lienzo) -> f32 {
    24.0 + l.flota
}

/// Cuántas portadas caben en una fila, y lo que mide cada una.
fn medidas(s: &State, l: &Lienzo) -> (usize, f32, f32) {
    let ficha = if hay_ficha(s, l) {
        s.ancho_detalle + 1.0
    } else {
        0.0
    };
    // Dos puntos de aire: con el redondeo, la última no puede saltar de fila.
    let ancho = ancho_panel(s, l) - ficha - 2.0 * margen(l) - 2.0;
    let minima = if l.compacto { 140.0 } else { MINIMA };
    let caben = (((ancho + HUECO) / (minima + HUECO)).floor() as usize).max(2);
    let mide = ((ancho - HUECO * (caben - 1) as f32) / caben as f32).floor();
    (caben, mide, (mide * PROPORCION).round())
}

fn rejilla(s: &State, l: &Lienzo, juegos: Vec<u64>) -> El {
    let (caben, mide, alto) = medidas(s, l);
    paso_de_la_ficha(s, hay_ficha(s, l));
    let vuelo = s.recogida.vuelo(&Lista {
        lugar: "compras",
        cuantas: juegos.len(),
        caben,
        reja: biblioteca::Reja {
            mide: [mide, alto + PIE],
            paso: [mide + HUECO, alto + PIE + HUECO],
        },
        aire: [ARRIBA, abajo(l)],
    });
    let juegos = std::sync::Arc::new(juegos);
    let claves = std::sync::Arc::clone(&juegos);
    let lienzo = l.clone();
    let rejilla = col()
        .key("rejilla-compras")
        .w_full()
        .gaps(HUECO, HUECO)
        .virtual_grid(
            juegos.len(),
            (mide, alto + PIE),
            move |_: &State, i| Cow::Owned(format!("compra-{}", claves[i])),
            move |s: &State, i| {
                let suya = s
                    .compras
                    .de(juegos[i])
                    .map_or_else(el, |c| una(s, &lienzo, c, [mide, alto]));
                match &vuelo {
                    Some(vuelo) => vuelo.lleva(suya, i),
                    None => suya,
                }
            },
        )
        .virtual_grid_cols(caben);
    let caja = col()
        .key(LISTA)
        .role("group")
        .label(t!("Tus compras en itch.io"))
        .w_full()
        .h_full()
        .px(margen(l))
        .pt(ARRIBA)
        .pb(abajo(l))
        .scroll(ScrollSpec::default())
        .child(rejilla);
    s.recogida.sigue(caja)
}

fn portada(s: &State, l: &Lienzo, c: &Compra, medidas: [f32; 2], radio: f32) -> El {
    let categoria = if c.es_juego {
        Category::Games
    } else {
        Category::Otros
    };
    let obra = estampas::con_su_ambiente(estampas::obra(categoria, &c.titulo), &c.titulo);
    let foto = c.caratula.as_deref();
    let tema = portadas::Tema {
        foto: foto.map_or(estampas::Foto::No, |u| caratulas::foto_de_fuera(s, u)),
        ..portadas::Tema::de(obra, &c.titulo)
    };
    portadas::portada(s, l, tema, medidas, radio)
}

/// «Mac y Windows»; si nadie lo dice, eso.
fn sistemas(para: &[Para]) -> String {
    let nombres: Vec<&str> = para.iter().map(|p| p.nombre()).collect();
    match nombres.as_slice() {
        [] => t!("No dice para qué sistema").to_owned(),
        varios => formato::enumerar(varios),
    }
}

/// Cómo está la copia de un juego, en dos palabras.
fn resumen(s: &State, juego: u64) -> Option<(String, &'static rune::Icon, bool)> {
    let c = &s.compras;
    let bajando: Vec<f32> = c
        .registro
        .encargos
        .iter()
        .filter(|e| e.juego == juego)
        .map(|e| match guardar::estado(s, juego, &e.archivo) {
            Estado::Bajando(cuanto) => cuanto,
            _ => 0.0,
        })
        .collect();
    if !bajando.is_empty() {
        let parte = bajando.iter().sum::<f32>() / bajando.len() as f32;
        return Some((
            tf!("Guardando, {:.0} %", parte * 100.0),
            &icons::BAJANDO,
            false,
        ));
    }
    if !guardar::nuevas(s, juego).is_empty() {
        return Some((t!("Versión nueva").to_owned(), &icons::CAMPANA, true));
    }
    let peor = c.copias(juego).find(|x| x.salud != Salud::Bien);
    if let Some(copia) = peor {
        return Some((copia.salud.corta().to_owned(), &icons::ALERTA, true));
    }
    c.copias(juego)
        .next()
        .map(|_| (t!("Guardado").to_owned(), &icons::HECHO, false))
}

fn una(s: &State, l: &Lienzo, c: &Compra, [ancho, alto]: [f32; 2]) -> El {
    let juego = c.juego;
    let radio = l.tk.r_card;
    let elegida = s.compras.elegidas.contains(&juego);
    let abierta = s.compras.abierta == Some(juego);
    let como = resumen(s, juego);
    let para = sistemas(&s.compras.para(c));
    let mut dicho = format!("{}, {para}", c.titulo);
    if let Some((d, ..)) = &como {
        dicho.push_str(&format!(", {d}"));
    }
    if elegida {
        dicho.push_str(t!(", elegido"));
    }
    let imagen = el()
        .w(ancho)
        .h(alto)
        .radius(radio)
        .child(portada(s, l, c, [ancho, alto], radio))
        .children(como.as_ref().map(|(dicho, icono, ojo)| {
            row()
                .absolute(8.0, alto - 14.0 - l.k.text_size(PLACA))
                .max_w(ancho - 16.0)
                .inert()
                .a11y_hidden()
                .child(
                    placa(
                        l,
                        dicho,
                        Some(*icono),
                        if *ojo { l.tk.warn } else { l.tk.tinta[0] },
                    )
                    .shrink()
                    .key("compra-chapa"),
                )
        }))
        .children((elegida || abierta).then(|| {
            // Por fuera de la portada: no le quita sitio ni la mueve.
            el().absolute(-4.0, -4.0)
                .w(ancho + 8.0)
                .h(alto + 8.0)
                .radius(radio + 4.0)
                .inert()
                .border(2.0, l.tk.accent)
        }))
        .children(cuentas::lista(s, Sitio::Itch).then(|| {
            el().absolute(ancho - 34.0, 4.0).child(casilla_de(
                l,
                elegida,
                elegida || !s.compras.elegidas.is_empty(),
                false,
                move |s, _, _| compras::elegir(s, juego),
            ))
        }));
    col()
        .key(format!("compra-{juego}"))
        .w(ancho)
        .h(alto + PIE)
        .gap(8.0)
        .hover_group()
        .role("button")
        .label(crate::idioma::dicho(dicho))
        .checked(elegida)
        .focusable(true)
        .focus_ring(2.0, 2.0, l.tk.accent)
        .radius(radio)
        .press_scale(0.985)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            // Con ⌘ se elige, como en el Finder.
            if tx.mods().cmd || tx.mods().shift {
                compras::elegir(s, juego);
            } else {
                compras::abrir(s, Some(juego));
            }
        })
        .child(imagen)
        .child(
            col()
                .w_full()
                .gap(2.0)
                .inert()
                .child(
                    text(c.titulo.clone())
                        .font(l.k.text(TextStyle::new(12.5, 600.0)))
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(dato(l, para)),
        )
}

/// La ficha de una compra: su portada, lo que toca hacer con ella y sus archivos.
fn ficha(s: &State, l: &Lienzo, mide: f32, primero: Option<&Primero>) -> Option<El> {
    let c = s.compras.de(s.compras.abierta?)?;
    let juego = c.juego;
    let sola = l.ancho < DOS_COLUMNAS;
    let ancho = (mide - 40.0).min(420.0);
    let titulo = c.titulo.clone();
    let mut partes = vec![sistemas(&s.compras.para(c))];
    if !c.autor.is_empty() {
        partes.insert(0, tf!("De {}", c.autor));
    }
    partes.extend(
        c.cuando
            .map(|d| tf!("en tu cuenta desde el {}", formato::fecha_publicada(d))),
    );
    let web = (!c.web.is_empty()).then(|| {
        Button::new(t!("Ver en itch.io"))
            .icon(&icons::ABRIR)
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State, tx: &mut Tx| compras::ver_en_su_web(s, juego, tx))
            .build(&l.k)
            .key("compra-web")
    });
    let cuerpo = col()
        .key("ficha-compra")
        .w_full()
        .h_full()
        .px(20.0)
        .pt(l.barra_ficha + 12.0)
        .pb(24.0)
        .gap(16.0)
        .scroll(ScrollSpec::default())
        .child(portada(
            s,
            l,
            c,
            [ancho, (ancho * PROPORCION).round()],
            l.tk.r_card,
        ))
        .child(dato(l, partes.join(" · ")).max_lines(0))
        .children(primero.map(|p| accion(l, juego, p)))
        .child(archivos(s, l, juego, primero))
        .children(guardados(s, l, juego))
        .child(row().w_full().children(web));
    Some(ficha_con_barra(
        l,
        |v| {
            barra_de_ficha(
                v,
                titulo.clone(),
                titulo,
                sola.then_some(t!("Volver a tus compras")),
                |s, _| compras::abrir(s, None),
            )
        },
        cuerpo,
    ))
}

/// Lo primero que se querría hacer con uno.
enum Primero {
    /// Bajar la versión nueva.
    AlDia,
    /// Usar una de sus copias: por dónde se llega a ella, qué y cómo se dice.
    Usar(guardar::Por, Que, String),
    /// Volver a bajar ese archivo: ninguna de sus copias vale.
    OtraVez(u64),
    /// Guardarlo, que no hay ninguna.
    Guardar,
}

/// Lo que ya se puede usar va delante de la versión nueva, que sigue en la lista de archivos.
fn que_hacer(s: &State, compra: &Compra) -> Option<Primero> {
    let juego = compra.juego;
    // Lo de este Mac delante; sin nada de aquí, lo primero que se pueda usar.
    let mut copias: Vec<_> = s.compras.copias(juego).collect();
    copias.sort_by_key(|c| {
        (
            c.archivo.tipo == Tipo::Extra,
            !c.archivo.para.contains(&Para::Mac),
            std::cmp::Reverse(c.cuando),
        )
    });
    let mut si_no = None;
    for c in copias.iter().filter(|c| !c.salud.no_vale()) {
        let Some((por, que, nombre)) = guardar::que_toca(s, c) else {
            continue;
        };
        // Tener la banda sonora no es tener el juego.
        if c.archivo.tipo != Tipo::Extra && guardar::es_usarla(que, &c.ruta) {
            let nombre = if que == Que::AbrirApp && compra.es_juego {
                t!("Jugar").to_owned()
            } else {
                nombre
            };
            return Some(Primero::Usar(por, que, nombre));
        }
        si_no.get_or_insert(Primero::Usar(por, que, nombre));
    }
    if !cuentas::lista(s, Sitio::Itch) {
        return si_no;
    }
    let en_ello = s.compras.registro.encargos.iter().any(|e| e.juego == juego);
    if !guardar::nuevas(s, juego).is_empty() {
        return (!en_ello).then_some(Primero::AlDia);
    }
    if si_no.is_some() || en_ello {
        return si_no;
    }
    let Some(mejor) = copias.first() else {
        return Some(Primero::Guardar);
    };
    let cual = mejor.archivo.id;
    let sigue = s
        .compras
        .archivos(juego)
        .is_some_and(|hay| hay.iter().any(|a| a.id == cual));
    (sigue && copias.iter().all(|c| c.salud.no_vale())).then_some(Primero::OtraVez(cual))
}

fn accion(l: &Lienzo, juego: u64, primero: &Primero) -> El {
    let boton = |nombre: String| {
        Button::new(crate::idioma::dicho(nombre))
            .control_size(ControlSize::Large)
            .skin(principal(&l.k, &l.tk))
    };
    let boton = match primero {
        Primero::AlDia => {
            boton(t!("Guardar la versión nueva").to_owned()).on_press(move |s: &mut State| {
                guardar::poner_al_dia(s, &[juego]);
            })
        }
        Primero::Usar(por, que, nombre) => {
            let (por, que) = (por.clone(), *que);
            let boton = boton(nombre.clone()).on_press(move |s: &mut State, tx: &mut Tx| {
                guardar::usar(s, &por, que, tx);
            });
            // «Jugar» lleva su dibujo aquí como en el resto de la app.
            if nombre == t!("Jugar") {
                boton.icon(&icons::SEGUIR)
            } else {
                boton
            }
        }
        Primero::OtraVez(archivo) => {
            let archivo = *archivo;
            boton(t!("Descargar otra vez").to_owned())
                .icon(&icons::DESCARGA)
                .on_press(move |s: &mut State| guardar::uno(s, juego, archivo))
        }
        Primero::Guardar => boton(t!("Guardar…").to_owned())
            .icon(&icons::DESCARGA)
            .on_press(move |s: &mut State| guardar::proponer(s, vec![juego])),
    };
    boton.build(&l.k).key("compra-principal").w_full()
}

fn archivos(s: &State, l: &Lienzo, juego: u64, primero: Option<&Primero>) -> El {
    let c = &s.compras;
    let Some(hay) = c.archivos(juego) else {
        let dentro = if let Some(mal) = c.sin_saber.get(&juego) {
            percance(
                l,
                "compra-sin-archivos",
                mal.frase(),
                [Button::new(t!("Volver a intentarlo"))
                    .on_press(move |s: &mut State| compras::otra_vez(s, juego))
                    .build(&l.k)
                    .key("compra-otra-vez")],
            )
        } else if c.preguntando.contains(&juego) {
            row()
                .gap(10.0)
                .items_center()
                .child(olita(l))
                .child(dato(l, t!("Mirando sus archivos")))
        } else {
            dato(l, t!("Aún no se sabe qué archivos tiene")).max_lines(0)
        };
        return dentro.live_region(LiveRegion::Polite);
    };
    if hay.is_empty() {
        return dato(
            l,
            t!("Su autor no ha dejado ningún archivo que descargar. Mira en su página."),
        )
        .max_lines(0);
    }
    bloque(
        l,
        t!("Archivos"),
        hay.iter()
            .map(|a| archivo(s, l, juego, a, ya_lo_hace(s, juego, primero, a.id))),
    )
}

/// «Mac · 1.2.3 · 340 MB».
fn detalle(a: &Archivo) -> String {
    let mut partes = Vec::new();
    if a.tipo == Tipo::Extra {
        partes.push(t!("Extra").to_owned());
    } else if a.demo {
        partes.push(t!("Demo").to_owned());
    }
    if !a.para.is_empty() {
        partes.push(sistemas(&a.para));
    } else if a.tipo == Tipo::Principal {
        partes.push(t!("No dice para qué sistema").to_owned());
    }
    partes.extend(a.version.dicha().map(|v| tf!("versión {v}")).or_else(|| {
        a.version
            .cuando()
            .map(|d| tf!("del {}", formato::fecha_publicada(d)))
    }));
    partes.extend(a.tamano.map(formato::tamano));
    partes.join(" · ")
}

/// ¿Es lo mismo que hace ya el botón principal de la ficha?
fn ya_lo_hace(s: &State, juego: u64, primero: Option<&Primero>, archivo: u64) -> bool {
    match primero {
        Some(Primero::AlDia) => {
            matches!(guardar::nuevas(s, juego)[..], [una] if una.id == archivo)
        }
        Some(Primero::OtraVez(cual)) => *cual == archivo,
        Some(Primero::Usar(..) | Primero::Guardar) | None => false,
    }
}

/// Un archivo y cómo está. Si `sobra`, lo que le falta lo hace el botón principal y aquí no se repite.
fn archivo(s: &State, l: &Lienzo, juego: u64, a: &Archivo, sobra: bool) -> El {
    let nombre = a.titulo.clone().unwrap_or_else(|| a.nombre.clone());
    let id = a.id;
    let como = guardar::estado(s, juego, a);
    let puede = cuentas::lista(s, Sitio::Itch) && !sobra;
    let boton =
        |que: &'static str| Button::new(crate::idioma::dicho(que)).control_size(ControlSize::Small);
    let guarda = |que: &'static str| {
        puede.then(|| {
            boton(que)
                .on_press(move |s: &mut State| guardar::uno(s, juego, id))
                .build(&l.k)
                .label(crate::idioma::dicho(format!("{que}: {nombre}")))
                .key(format!("compra-guardar-{id}"))
        })
    };
    let (nota, mando) = match &como {
        _ if a.fuera => (
            Some(dato(l, t!("Está en otra web: se descarga desde su página")).max_lines(0)),
            None,
        ),
        Estado::Sin => (None, guarda(t!("Guardar"))),
        Estado::Bajando(cuanto) => (
            Some(avance_largo(
                s,
                l,
                *cuanto,
                tf!("Guardando {nombre}, {:.0} %", cuanto * 100.0),
            )),
            None,
        ),
        Estado::Parada => (
            Some(estado(
                l,
                &icons::ALERTA,
                t!("Se ha parado. En Descargas verás por qué"),
                l.tk.warn,
            )),
            Some(
                boton(t!("Ver en Descargas"))
                    .on_press(|s: &mut State| s.ir_a(Pantalla::Descargas))
                    .build(&l.k)
                    .key(format!("compra-ver-{id}")),
            ),
        ),
        Estado::Vieja(copia) => {
            let suya = copia
                .archivo
                .version
                .dicha()
                .unwrap_or_else(|| formato::fecha(copia.cuando));
            (
                Some(estado(
                    l,
                    &icons::CAMPANA,
                    tf!("Tienes la {suya}"),
                    l.tk.warn,
                )),
                guarda(t!("Guardar la nueva")),
            )
        }
        Estado::Copia(copia) if copia.salud == Salud::Bien => (
            Some(estado(l, &icons::HECHO, copia.salud.frase(), l.tk.ok)),
            None,
        ),
        Estado::Copia(copia) => (
            Some(estado(l, &icons::ALERTA, copia.salud.frase(), l.tk.warn)),
            copia
                .salud
                .no_vale()
                .then(|| guarda(t!("Descargar otra vez")))
                .flatten(),
        ),
    };
    row()
        .key(format!("archivo-{id}"))
        .w_full()
        .py(10.0)
        .gap(12.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(nombre.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .wrap_anywhere()
                        .max_lines(2),
                )
                .child(dato(l, detalle(a)).max_lines(0))
                .children(nota),
        )
        .children(mando)
}

/// Dónde está lo guardado, y las versiones de antes.
fn guardados(s: &State, l: &Lienzo, juego: u64) -> Option<El> {
    let mut suyas: Vec<_> = s.compras.copias(juego).collect();
    suyas.sort_by_key(|c| std::cmp::Reverse(c.cuando));
    let filas: Vec<El> = suyas
        .iter()
        .map(|c| {
            let cual = c.archivo.version.dicha().map_or_else(
                || formato::fecha(c.cuando),
                |v| tf!("{v}, el {}", formato::fecha(c.cuando)),
            );
            par(l, &cual, &formato::ruta_visible(&c.ruta))
        })
        .collect();
    (!filas.is_empty()).then(|| bloque(l, t!("Lo que has guardado"), filas))
}

/// Los cuadros de aquí.
pub(in crate::vista) fn partes(s: &State, l: &Lienzo, c: &Cuadro) -> Partes {
    match c {
        Cuadro::Entrar { espera, fallo } => cuadro_de_entrar(l, espera.is_some(), fallo.as_deref()),
        Cuadro::Guardar { juegos, .. } => cuadro_de_guardar(s, l, juegos),
    }
}

fn cuadro_de_entrar(l: &Lienzo, esperando: bool, fallo: Option<&str>) -> Partes {
    let parrafo = |dicho: &'static str| {
        text(dicho)
            .font(l.k.ty.ui)
            .color(l.tk.tinta[1])
            .wrap()
            .w_full()
    };
    let como = match fallo {
        Some(motivo) => estado(l, &icons::ALERTA, motivo.to_owned(), l.tk.bad),
        None if esperando => row().gap(10.0).items_center().child(olita(l)).child(
            dato(l, t!("Esperando a que digas que sí en itch.io"))
                .max_lines(0)
                .min_w(0.0),
        ),
        None => el(),
    };
    let cuerpo = col()
        .w_full()
        .gap(12.0)
        .child(parrafo(t!(
            "En la página que se ha abierto, entra en itch.io y di que sí. Undaload no ve tu contraseña."
        )))
        .child(parrafo(t!(
            "Con ese permiso puede ver qué has comprado y descargarlo. No puede comprar, pagar ni borrar nada."
        )))
        .child(como.live_region(LiveRegion::Polite));
    let pie = botones(
        l,
        Button::new(t!("Abrir la página otra vez"))
            .icon(&icons::ABRIR)
            .skin(principal(&l.k, &l.tk))
            .on_press(entrar::entrar)
            .build(&l.k)
            .key("abrir-itch"),
    );
    (
        t!("Entrar en itch.io"),
        t!("Se entra en su web."),
        cuerpo,
        pie,
    )
}

fn cuadro_de_guardar(s: &State, l: &Lienzo, juegos: &[u64]) -> Partes {
    let g = &s.preferencias.compras;
    let suya = guardar::cuenta(s, juegos);
    let carpeta = guardar::carpeta(s);
    let ausente = undaload_engines::salud::volumen_ausente(&carpeta);
    let sistemas = Para::TODOS.map(|p| {
        Checkbox::new(g.para.contains(&p))
            .label(p.nombre())
            .on_toggle(move |s: &mut State| guardar::alternar(s, p))
            .build(&l.k)
            .min_h(DIANA)
            .key(format!("guardar-{}", p.nombre()))
    });
    let extras = Checkbox::new(g.extras)
        .label(t!("También la música, los libros y los demás extras"))
        .wrap()
        .on_toggle(|s: &mut State| {
            crate::runtime::preferir(s, |p| p.compras.extras = !p.compras.extras);
        })
        .build(&l.k)
        .min_h(DIANA)
        .key("guardar-extras");
    let solas = Checkbox::new(g.solas)
        .label(t!("Guardar solas las versiones nuevas, una vez al día"))
        .wrap()
        .on_toggle(guardar::alternar_solas)
        .build(&l.k)
        .min_h(DIANA)
        .key("guardar-solas");
    let donde = row()
        .w_full()
        .py(10.0)
        .gap(12.0)
        .items_center()
        .child(icon(&icons::DISCO, 18.0).color(l.tk.tinta[1]))
        .child(
            text(formato::ruta_visible(&carpeta))
                .key("guardar-donde")
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .wrap_anywhere()
                .max_lines(2)
                .elide_middle()
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0),
        )
        .child(
            Button::new(t!("Cambiar…"))
                .control_size(ControlSize::Small)
                .on_press(guardar::elegir_carpeta)
                .build(&l.k)
                .label(t!("Cambiar dónde se guarda"))
                .key("guardar-carpeta"),
        );
    let libre = ausente
        .is_none()
        .then(|| crate::sitio::libre(s, Some(guardar::la_que_hay(&carpeta))))
        .flatten();
    let cabe = libre.is_none_or(|libre| suya.ocupan <= libre);
    let mut dichos: Vec<El> = Vec::new();
    if let Some(disco) = &ausente {
        dichos.push(estado(
            l,
            &icons::DISCO_FUERA,
            guardar::sin_disco(disco),
            l.tk.warn,
        ));
    }
    if suya.por_saber > 0 {
        let faltan = formato::cantidad(suya.por_saber as u64);
        dichos.push(
            row().gap(10.0).items_center().child(olita(l)).child(
                dato(
                    l,
                    match suya.por_saber {
                        1 => t!("Mirando qué archivos tiene").to_owned(),
                        _ => tf!("Mirando qué archivos tienen: faltan {faltan}"),
                    },
                )
                .max_lines(0)
                .min_w(0.0),
            ),
        );
    } else {
        dichos.push(total(l, &suya, libre, cabe));
    }
    if suya.sin_nada > 0 && !g.para.is_empty() {
        dichos.push(
            dato(
                l,
                match suya.sin_nada {
                    1 => t!("1 no tiene nada para lo que has marcado").to_owned(),
                    n => tf!(
                        "{} no tienen nada para lo que has marcado",
                        formato::cantidad(n as u64)
                    ),
                },
            )
            .max_lines(0),
        );
    }
    if suya.sin_saber > 0 {
        dichos.push(estado(
            l,
            &icons::ALERTA,
            match suya.sin_saber {
                1 => {
                    t!("De 1 no se ha podido saber qué archivos tiene: ese no se guarda").to_owned()
                }
                n => tf!("De {n} no se ha podido saber qué archivos tienen: esos no se guardan"),
            },
            l.tk.warn,
        ));
    }
    let cuerpo = col()
        .w_full()
        .gap(14.0)
        .child(
            col()
                .w_full()
                .gap(8.0)
                .role("group")
                .label(t!("Para qué sistemas"))
                .child(dato(l, t!("Para qué sistemas")))
                .child(
                    row()
                        .w_full()
                        .gaps(8.0, 18.0)
                        .flex_wrap()
                        .children(sistemas),
                )
                .child(extras),
        )
        .child(superficie(l).child(donde))
        .child(solas)
        .child(linea(l))
        .child(
            col()
                .key("guardar-total")
                .w_full()
                .gap(6.0)
                .live_region(LiveRegion::Polite)
                .children(dichos),
        );
    let listo = suya.por_saber == 0 && !suya.archivos.is_empty() && cabe && ausente.is_none();
    let pie = botones(
        l,
        Button::new(t!("Guardar"))
            .skin(principal(&l.k, &l.tk))
            .disabled(!listo)
            .on_press(guardar::aceptar)
            .build(&l.k)
            .key("aceptar-compras"),
    );
    (
        t!("Guardar tus compras"),
        t!("Se descargan de itch.io con tu cuenta y pasan el mismo análisis que todo."),
        cuerpo,
        pie,
    )
}

/// Cuánto es, y si cabe.
fn total(l: &Lienzo, c: &guardar::Cuenta, libre: Option<u64>, cabe: bool) -> El {
    if c.archivos.is_empty() {
        let dicho = if c.ya > 0 {
            t!("Ya está todo guardado")
        } else {
            t!("No hay nada que guardar con lo que has marcado")
        };
        return dato(l, dicho).max_lines(0);
    }
    let cuantos = match c.archivos.len() {
        1 => t!("1 archivo").to_owned(),
        n => tf!("{} archivos", formato::cantidad(n as u64)),
    };
    let ocupan = formato::tamano(c.ocupan);
    let ocupan = if c.a_ojo {
        tf!("al menos {ocupan}")
    } else {
        ocupan
    };
    let quedan = libre.map(formato::tamano);
    match (cabe, quedan) {
        (true, Some(quedan)) => dato(l, tf!("{cuantos}, {ocupan}. Quedan {quedan}"))
            .max_lines(0)
            .color(l.tk.tinta[0]),
        (true, None) => dato(l, format!("{cuantos}, {ocupan}"))
            .max_lines(0)
            .color(l.tk.tinta[0]),
        (false, quedan) => estado(
            l,
            &icons::ALERTA,
            tf!(
                "No caben: {cuantos}, {ocupan}, y quedan {}",
                quedan.unwrap_or_default()
            ),
            l.tk.bad,
        ),
    }
}
