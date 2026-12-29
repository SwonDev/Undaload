//! La Biblioteca: rejilla, lista o columnas de lo que ya se tiene, con su ficha al lado. Solo se construye
//! lo que se ve, así que diez mil archivos cuestan lo mismo que veinte.

mod columnas;
pub(super) mod compras;
mod cuadros;
mod espacio;
mod ficha;
pub(crate) mod lateral;
mod lista;
mod obra;
pub(super) mod papelera;
mod rejilla;
mod semana;
mod servidor;
mod suyos;
pub(super) mod textos;
mod vistos;

use std::collections::HashMap;
use std::rc::Rc;

use crate::idioma::text;
use rune::{Align, Color, Drag, El, KeyEvent, Phase, Pixels, TextStyle, Tx, col, el, icon, row};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, SegmentedControl, Skeleton,
    TextInput,
};
use undaload_engines::descomprimir::Marcha;

pub(super) use cuadros::partes;

use super::piezas::{
    Desliza, ayuda, con_ficha, cristal, dato, margen, paso_de_la_ficha, principal, tarda,
};
use super::resultados::DOS_COLUMNAS;
use super::{CABECERA, Lienzo, Turno, por_turnos};
use crate::biblioteca::aparte::{self, Aparte};
use crate::biblioteca::{
    self, Clase, Donde, Entrada, Ficha, Filtro, Sitio, Toque, Vista, acciones, al_lado, averiguar,
    organizar,
};
use crate::descarga::{Acceso, Que};
use crate::estampas::Foto;
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::state::{Fila, State};
use crate::vista::piezas::Dice as _;

/// Clave de lo que se desplaza: la rejilla o la lista.
pub(crate) const LISTA: &str = "biblioteca-lista";
/// Desde este ancho cabe la vista por columnas.
const PARA_COLUMNAS: f32 = 980.0;
/// Alto de la barra de lo elegido, con su hueco.
const BARRA: f32 = 74.0;

/// Hasta estas no hacen falta filtros.
const POCAS: usize = 8;
/// Aire por encima de la primera fila.
const ARRIBA: f32 = 8.0;
/// A esta distancia del borde, elegir con el marco baja o sube la lista.
const BORDE: f32 = 28.0;

/// Las descargas de lo que se ve, una vez por vista.
pub(super) type Filas = Rc<HashMap<String, Fila>>;

/// ¿Se ve la ficha en lugar de la lista?
pub(super) fn solo_ficha(s: &State, l: &Lienzo) -> bool {
    if s.biblioteca.sitio == Sitio::Compras {
        return compras::solo_ficha(s, l);
    }
    s.biblioteca.abierta.is_some() && l.ancho < DOS_COLUMNAS && vista_de(s, l) != Vista::Columnas
}

/// La vista que cabe: en estrecho no hay sitio para columnas.
fn vista_de(s: &State, l: &Lienzo) -> Vista {
    match s.preferencias.biblioteca.vista {
        Vista::Columnas if l.ancho < PARA_COLUMNAS => Vista::Lista,
        vista => vista,
    }
}

/// ¿Tiene algo que enseñar? Con el índice sin leer, no se sabe.
pub fn vacia(s: &State) -> bool {
    let b = &s.biblioteca;
    b.cargada
        && b.cuentas.todo == 0
        && !b.mirando
        && !matches!(b.sitio, Sitio::Papelera | Sitio::Adultos | Sitio::Compras)
}

/// ¿Es una pantalla de las de la ola, sin nada que leer debajo? Entonces lleva también su agua.
pub(super) fn con_agua(s: &State) -> bool {
    let b = &s.biblioteca;
    if crate::musica::en_su_seccion(s) {
        let m = &s.musica;
        return m.leida && m.fichas.is_empty() && m.listas.is_empty();
    }
    if b.sitio == Sitio::Compras {
        let c = &s.compras;
        let leyendo = crate::compras::dentro(s) && c.registro.leida.is_none() && c.fallo.is_none();
        return !leyendo
            && (c.registro.lista.is_empty() || crate::compras::a_la_vista(s).is_empty());
    }
    if !b.cargada {
        return b.indice_fallo.is_some();
    }
    match b.sitio {
        // Con pocas cosas queda sitio debajo para la orilla.
        Sitio::Papelera => b.papelera.len() <= papelera::POCAS,
        Sitio::Semana => b.semana.is_none(),
        Sitio::Espacio | Sitio::Compras => false,
        Sitio::Adultos if crate::candado::cerrado(s) => false,
        _ if vacia(s) => true,
        _ => {
            b.entradas.is_empty()
                && !b.calculando()
                && !con_textos(s)
                && s.preferencias.biblioteca.vista != Vista::Columnas
        }
    }
}

/// ¿Se ve la lista de lo tirado?
pub(super) fn en_la_papelera(s: &State) -> bool {
    s.biblioteca.sitio == Sitio::Papelera && !s.biblioteca.papelera.is_empty()
}

pub fn pantalla(s: &State, l: &Lienzo) -> El {
    s.biblioteca.dibujadas.borrow_mut().clear();
    s.biblioteca.cabe_la_ficha.set(l.ancho >= DOS_COLUMNAS);
    s.biblioteca.en_columnas.set(false);
    // No sale del índice: se ve aunque aún se esté leyendo.
    if s.biblioteca.sitio == Sitio::Compras {
        return compras::pantalla(s, l);
    }
    let filas: Filas = Rc::new(biblioteca::filas_por_id(s));
    if solo_ficha(s, l)
        && let Some(ficha) = ficha::ficha(s, l, &filas, l.ancho)
    {
        return ficha;
    }
    let columnas = vista_de(s, l) == Vista::Columnas
        && matches!(s.biblioteca.sitio, Sitio::Todo | Sitio::Clase(_));
    s.biblioteca.en_columnas.set(columnas);
    let ficha = (l.ancho >= DOS_COLUMNAS && al_lado::a_la_vista(s))
        .then(|| ficha::ficha(s, l, &filas, s.ancho_detalle))
        .flatten();
    paso_de_la_ficha(s, ficha.is_some());
    if vista_de(s, l) == Vista::Rejilla {
        // En la lista salen columnas nuevas entre las que ya estaban.
        s.recogida.que_corra();
    }
    // Con la ficha al lado, a lo de arriba le queda menos sitio.
    let estrecho = &Lienzo {
        panel: l.panel - ficha.as_ref().map_or(0.0, |_| s.ancho_detalle),
        ..l.clone()
    };
    let contenido = match s.biblioteca.sitio {
        // Tampoco sale del índice: lo que se acaba de tirar se ve aunque aún se esté leyendo.
        Sitio::Papelera => papelera::papelera(s, l),
        _ if !s.biblioteca.cargada => match &s.biblioteca.indice_fallo {
            Some(motivo) => super::piezas::vacio(
                s,
                l,
                t!("No se ha podido abrir tu Biblioteca"),
                &tf!("Tus archivos siguen donde estaban: {motivo}."),
                Some(mirar_otra_vez(l)),
            ),
            None => leyendo(s, l),
        },
        Sitio::Adultos if crate::candado::cerrado(s) => con_candado(s, l),
        Sitio::Espacio => espacio::espacio(s, l),
        Sitio::Semana => semana::hoja(s, l),
        _ if vacia(s) => sin_nada(s, l),
        _ if obra::es_serie(s) && !columnas => obra::pagina(s, l, &filas),
        _ if columnas => columnas::columnas(s, l, estrecho.panel),
        // Aún no se sabe si hay algo: lo mismo que al cargar, y no un hueco en blanco.
        _ if s.biblioteca.entradas.is_empty() && s.biblioteca.calculando() => hueso(s, l),
        _ if con_textos(s) => textos::lista(s, l),
        _ if s.biblioteca.entradas.is_empty() => nada_asi(s, l),
        _ => match vista_de(s, l) {
            Vista::Rejilla => rejilla::rejilla(s, l, &filas),
            Vista::Lista | Vista::Columnas => lista::lista(s, l, &filas),
        },
    };
    let barra = barra_de_elegidas(s, l);
    let pie_elegidas = if barra.is_some() { 74.0 } else { 0.0 };
    let cuerpo = el()
        .w_full()
        .h_full()
        .child(
            col()
                .w_full()
                .h_full()
                .child(
                    el().w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .pb(pie_elegidas)
                        .child(contenido),
                )
                .children(textos::al_pie(s, l))
                .children(lo_de_aparte(s, l)),
        )
        .children(barra);
    con_lo_que_se_suelta(con_ficha(
        s,
        l,
        super::piezas::ancho_panel(s, l),
        col()
            .key(acciones::ANCLA)
            .w_full()
            .h_full()
            .child(cabecera(s, estrecho))
            .children((l.compacto && !vacia(s)).then(|| lateral::tira(s, l)))
            .children(filtros(s, estrecho))
            .children(sin_poder_mirar(s, estrecho))
            .children(por_ver(s, estrecho))
            .children(ofrecer(s, estrecho))
            .child(
                el().key("biblioteca-cuerpo")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .child(cuerpo),
            ),
        ficha,
    ))
}

/// ¿Se enseña dónde sale por dentro? Si lo pide la persona o si nada se llama así.
fn con_textos(s: &State) -> bool {
    let b = &s.biblioteca;
    (b.textos.viendo || b.entradas.is_empty())
        && !b.buscar.text.trim().is_empty()
        && (!biblioteca::textos::a_la_vista(s).is_empty()
            || !biblioteca::textos::salen_ademas(s).is_empty())
}

/// Lo que se suelta en la Biblioteca viene de fuera, o es lo mismo que ya hay.
pub(super) fn con_lo_que_se_suelta(pieza: El) -> El {
    pieza.on_drop_files(|s: &mut State, rutas: &[std::path::PathBuf], tx: &mut Tx| {
        if let Some(donde) = tx.drop_point() {
            s.brillos.apuntar(donde.window_x, donde.window_y);
            s.estallar();
        }
        if rutas.iter().any(|r| crate::runtime::es_torrent(r)) {
            crate::runtime::recibir_archivos(s, rutas);
        } else if acciones::conocidos(s, rutas).is_empty() {
            acciones::traer(s, rutas);
        }
        s.arrastrando = false;
    })
}

fn titulo(s: &State) -> String {
    let b = &s.biblioteca;
    if let Some(g) = &b.dentro {
        return g.titulo.clone();
    }
    match &b.sitio {
        Sitio::Todo => t!("Biblioteca").to_owned(),
        Sitio::Clase(c) => c.titulo().to_owned(),
        Sitio::Favoritos => t!("Favoritos").to_owned(),
        Sitio::Adultos => t!("Adultos").to_owned(),
        Sitio::Coleccion(id) => b
            .colecciones
            .iter()
            .find(|c| c.id == *id)
            .map_or_else(|| t!("Colección").to_owned(), |c| c.nombre.clone()),
        Sitio::Papelera => t!("Papelera").to_owned(),
        Sitio::Espacio => t!("Espacio"; "en el disco").to_owned(),
        Sitio::Semana => t!("La semana").to_owned(),
        Sitio::Compras => t!("Tus compras en itch.io").to_owned(),
    }
}

/// «842 elementos», «12 de 842».
fn cuantos(s: &State) -> Option<String> {
    let b = &s.biblioteca;
    let tapado = b.sitio == Sitio::Adultos && crate::candado::cerrado(s);
    // Buscando por dentro de los textos, la lista lleva su cuenta.
    if !b.cargada || vacia(s) || tapado || con_textos(s) {
        return None;
    }
    let total = match &b.sitio {
        Sitio::Todo => b.cuentas.todo,
        Sitio::Clase(c) => b.cuentas.clases.get(c).map_or(0, |(n, _)| *n),
        Sitio::Favoritos => b.cuentas.favoritos,
        Sitio::Adultos => b.cuentas.adultos,
        Sitio::Coleccion(id) => b
            .colecciones
            .iter()
            .find(|c| c.id == *id)
            .map_or(0, |c| biblioteca::a_la_vista_en(b, c)),
        // Vacía ya se dice debajo; y sin haberla podido leer no se sabe.
        Sitio::Papelera if b.papelera.is_empty() => return None,
        Sitio::Papelera => {
            let n = b.papelera.len();
            return Some(match n {
                1 => t!("1 archivo").to_owned(),
                n => tf!("{} archivos", formato::cantidad(n as u64)),
            });
        }
        Sitio::Espacio | Sitio::Semana | Sitio::Compras => return None,
    };
    let numero = |n: usize| formato::cantidad(n as u64);
    if b.dentro.is_some() {
        // Dentro de una obra se ven sus archivos.
        let archivos: usize = b.entradas.iter().map(|e| e.ids.len()).sum();
        return Some(match archivos {
            1 => t!("1 archivo").to_owned(),
            n => tf!("{} archivos", numero(n)),
        });
    }
    // Por fecha van una a una, y se cuenta lo que se ve.
    if let Sitio::Clase(c) = b.sitio
        && biblioteca::una_a_una(&b.sitio, s.preferencias.biblioteca.orden)
    {
        return Some(match c {
            Clase::Videos if b.entradas.len() == 1 => t!("1 vídeo").to_owned(),
            Clase::Videos => tf!("{} vídeos", numero(b.entradas.len())),
            _ => c.cuenta(b.entradas.len()),
        });
    }
    Some(match (b.obras, total) {
        (1, 1) => t!("1 elemento").to_owned(),
        // Una colección se lleva entera a un disco o a otro sitio: lo que ocupa es lo que se quiere saber.
        (n, total) if n == total && n > 0 && matches!(b.sitio, Sitio::Coleccion(_)) => {
            let ocupa: u64 = b.entradas.iter().map(|e| e.tamano).sum();
            format!(
                "{} · {}",
                tf!("{} elementos", numero(n)),
                formato::tamano(ocupa)
            )
        }
        (n, total) if n == total => tf!("{} elementos", numero(n)),
        (n, total) => tf!("{} de {}", numero(n), numero(total)),
    })
}

/// ¿Queda sitio en la cabecera para decir cuántos hay? A 1120, con la ficha al lado, sí.
fn cabe_la_cuenta(l: &Lienzo) -> bool {
    l.compacto || l.panel / l.k.text_scale() >= 510.0
}

/// ¿Va la cabecera con lo justo? También en ancho, si la letra es grande.
fn con_lo_justo(l: &Lienzo) -> bool {
    l.panel / l.k.text_scale() < 760.0
}

fn cabecera(s: &State, l: &Lienzo) -> El {
    let b = &s.biblioteca;
    let archivos = !matches!(
        b.sitio,
        Sitio::Papelera | Sitio::Espacio | Sitio::Semana | Sitio::Compras
    );
    let mut fila = row()
        .key("cabecera-biblioteca")
        .w_full()
        .h(CABECERA)
        .px(margen(l))
        .gap(10.0)
        .items_center()
        .window_drag();
    if b.dentro.is_some() {
        fila = fila.child(
            IconButton::new(&icons::VOLVER)
                .variant(IconButtonVariant::Ghost)
                .dice(t!("Volver"))
                .on_press(biblioteca::volver)
                .build(&l.k)
                .key("volver-biblioteca"),
        );
    } else if b.sitio == Sitio::Papelera && s.donde.viene_de_descargas() {
        fila = fila.child(
            IconButton::new(&icons::VOLVER)
                .variant(IconButtonVariant::Ghost)
                .dice(t!("Volver a Descargas"))
                .on_press(|s: &mut State| s.ir_a(crate::state::Pantalla::Descargas))
                .build(&l.k)
                .key("volver-a-descargas"),
        );
    }
    fila = fila.child(
        row()
            .grow(1.0)
            .min_w(0.0)
            .gap(10.0)
            .items_baseline()
            .child(
                text(titulo(s))
                    .key("titulo-biblioteca")
                    .role("heading")
                    .font(l.k.ty.body_medium)
                    .color(l.tk.tinta[0])
                    .truncate(),
            )
            // Con la letra grande no caben los dos, y lo que hace falta es saber dónde se está.
            .children(cuantos(s).filter(|_| cabe_la_cuenta(l)).map(|n| {
                dato(l, n)
                    .key("cuantos")
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[2])
            })),
    );
    // Lo que se tira ya lo cuenta el aviso.
    let en_curso = b
        .en_marcha
        .as_ref()
        .filter(|_| !s.yendose.de_la_biblioteca());
    if let Some((que, avance)) = en_curso {
        fila = fila.child(en_marcha(l, que, *avance, b.marcha.as_deref()));
    }
    if b.mirando && en_curso.is_none() {
        textos! { const LEYENDO: &str = t!("Leyendo la carpeta"); }
        fila = fila.child(if l.compacto {
            // Con palabras no quedaría sitio para el título.
            el().key("en-marcha")
                .shrink()
                .role("status")
                .label(crate::idioma::dicho(*LEYENDO))
                .child(super::marea::olita(l))
        } else {
            en_marcha(l, *LEYENDO, None, None)
        });
    }
    if let Some(c) = &b.convirtiendo {
        fila = fila.child(convirtiendo(l, c));
    }
    // Sin nada que buscar ni ordenar, no hay con qué.
    let tapado = b.sitio == Sitio::Adultos && crate::candado::cerrado(s);
    if !archivos || vacia(s) || tapado {
        return fila;
    }
    if !l.compacto {
        let campo = TextInput::new(&b.buscar)
            .label(t!("Filtrar aquí, en la Biblioteca"))
            .placeholder(ayuda(t!("Filtrar aquí")))
            .width(Some(if con_lo_justo(l) { 130.0 } else { 190.0 }))
            .on_edit(|s: &mut State| &mut s.biblioteca.buscar)
            .on_change(|s: &mut State, _: &mut Tx| biblioteca::buscado(s))
            .build(&l.k);
        fila = fila.child(super::campo::de_aqui(
            s,
            campo,
            "buscar-biblioteca",
            &b.buscar,
            None,
        ));
    }
    let con_ordenes = biblioteca::consulta::Consulta::leer(&b.buscar.text).con_condiciones();
    if con_ordenes && b.sitio != Sitio::Adultos {
        fila = fila.child(
            IconButton::new(&icons::COLECCION)
                .variant(IconButtonVariant::Ghost)
                .dice(t!("Guardar esta búsqueda como colección"))
                .on_press(acciones::guardar_busqueda)
                .build(&l.k)
                .key("guardar-busqueda"),
        );
    }
    if con_lo_justo(l) {
        // Dos carpetas seguidas y sin nombre no se distinguen: van en el menú de la sección, con el suyo.
        let mas = IconButton::new(&icons::MAS_OPCIONES)
            .variant(IconButtonVariant::Ghost)
            .dice(t!("Más opciones"))
            .on_press(|s: &mut State, tx: &mut Tx| {
                menus::abrir(s, Sobre::del_fondo(s), "mas-biblioteca", tx);
            })
            .build(&l.k)
            .key("mas-biblioteca");
        return fila
            .child(mas)
            .children((!l.compacto).then(|| boton_de_la_ficha(s, l)))
            .child(selector(s, l));
    }
    // Al cerrar la ficha los demás corren hacia el borde: lo que llega espera a que hayan pasado.
    let llega = |pieza: El| s.recogida.al_llegar(pieza);
    fila = fila.child(llega(
        Button::new(t!("Poner en carpetas"))
            .variant(ButtonVariant::Ghost)
            .on_press(organizar::las_que_se_ven)
            .build(&l.k)
            .key("organizar"),
    ));
    if crate::compras::se_ofrece(s) && matches!(b.sitio, Sitio::Todo | Sitio::Clase(Clase::Juegos))
    {
        fila = fila.child(
            IconButton::new(&icons::BOLSA)
                .variant(IconButtonVariant::Ghost)
                .dice(t!("Tus compras en itch.io"))
                .on_press(crate::compras::ir)
                .build(&l.k)
                .key("ir-a-compras"),
        );
    }
    // Donde se está eligiendo: en lo demás, en su menú.
    let de_ver = matches!(b.sitio, Sitio::Clase(Clase::Peliculas | Clase::Series));
    if de_ver && crate::hoy::se_ofrece(s) {
        fila = fila.child(
            IconButton::new(&icons::PELICULA)
                .variant(IconButtonVariant::Ghost)
                .dice(t!("¿Qué veo hoy?"))
                .on_press(crate::hoy::abrir)
                .build(&l.k)
                .key("que-veo"),
        );
    }
    // Las suyas, donde se ven: es lo único que se le añade a la Biblioteca.
    let anadir = IconButton::new(&icons::CARPETA_MAS)
        .variant(IconButtonVariant::Ghost)
        .label(t!("Añadir una carpeta tuya"))
        .on_press(acciones::elegir_carpeta)
        .build(&l.k)
        .key("anadir-carpeta-aqui");
    fila.child(llega(anadir))
        .child(boton_de_la_ficha(s, l))
        .child(selector(s, l))
}

/// Una sección con lista propia, con la ficha de la elegida al lado y la barra encima, como las demás. En estrecho, la
/// ficha ocupa su sitio.
pub(in crate::vista) fn con_su_ficha(
    s: &State,
    l: &Lienzo,
    dentro: impl FnOnce(&Lienzo) -> El,
) -> El {
    s.biblioteca.cabe_la_ficha.set(l.ancho >= DOS_COLUMNAS);
    s.biblioteca.en_columnas.set(false);
    let filas: Option<Filas> = al_lado::a_la_vista(s).then(|| Rc::new(biblioteca::filas_por_id(s)));
    let suya = |ancho: f32| ficha::ficha(s, l, filas.as_ref()?, ancho);
    let al_lado_cabe = l.ancho >= DOS_COLUMNAS;
    if !al_lado_cabe && let Some(ficha) = suya(l.ancho) {
        return ficha;
    }
    let ficha = al_lado_cabe.then(|| suya(s.ancho_detalle)).flatten();
    let estrecho = Lienzo {
        panel: l.panel - ficha.as_ref().map_or(0.0, |_| s.ancho_detalle),
        ..l.clone()
    };
    let barra = barra_de_elegidas(s, l);
    let pie = if barra.is_some() { BARRA } else { 0.0 };
    let cuerpo = el()
        .w_full()
        .h_full()
        .child(
            el().w_full()
                .h_full()
                .pb(pie)
                .child(dentro(&estrecho).w_full().h_full()),
        )
        .children(barra);
    con_ficha(s, l, super::piezas::ancho_panel(s, l), cuerpo, ficha)
}

/// Enseña la ficha de la elegida o la esconde. Se queda como se deje.
pub(in crate::vista) fn boton_de_la_ficha(s: &State, l: &Lienzo) -> El {
    let puesta = al_lado::a_la_vista(s);
    IconButton::new(&icons::FICHA_AL_LADO)
        .variant(IconButtonVariant::Ghost)
        .dice(if puesta {
            t!("Esconder la ficha (⌘I)")
        } else {
            t!("Ver la ficha (⌘I)")
        })
        .pressed(puesta)
        .on_press(|s: &mut State, tx: &mut Tx| al_lado::alternar(s, tx))
        .build(&l.k)
        .key("ver-ficha")
}

/// Lo que se está haciendo con los archivos.
fn en_marcha(l: &Lienzo, que: &str, avance: Option<(usize, usize)>, marcha: Option<&Marcha>) -> El {
    let dicho = match avance {
        None if marcha.is_some_and(|m| m.parte().is_some()) => {
            let parte = marcha.and_then(Marcha::parte).unwrap_or_default();
            tf!("{que} · {:.0} %", parte * 100.0)
        }
        Some((van, total)) if total > 1 => tf!("{que} · {van} de {total}"),
        _ => que.to_owned(),
    };
    row()
        .key("en-marcha")
        .shrink()
        .min_w(0.0)
        .gap(8.0)
        .items_center()
        .role("status")
        .child(super::marea::olita(l))
        .child(dato(l, dicho).font_features([(*b"tnum", 1)]).truncate())
        .children(marcha.map(|_| {
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::Ghost)
                .dice(t!("Dejarlo"))
                .on_press(acciones::parar)
                .build(&l.k)
                .key("parar-comprimir")
        }))
}

/// Un vídeo o un libro convirtiéndose: tarda, así que se puede parar.
fn convirtiendo(l: &Lienzo, c: &acciones::Convirtiendo) -> El {
    let dicho = match c.parte {
        Some(parte) => tf!("{} · {:.0} %", c.titulo, parte * 100.0),
        None => c.titulo.clone(),
    };
    row()
        .key("convirtiendo")
        .shrink()
        .min_w(0.0)
        .gap(6.0)
        .items_center()
        .role("status")
        .child(dato(l, dicho).font_features([(*b"tnum", 1)]).truncate())
        .child(
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::Ghost)
                .dice(t!("Dejar de convertir"))
                .on_press(acciones::no_convertir)
                .build(&l.k)
                .key("no-convertir"),
        )
}

fn selector(s: &State, l: &Lienzo) -> El {
    let caben: Vec<Vista> = Vista::TODAS
        .into_iter()
        .filter(|v| *v != Vista::Columnas || l.ancho >= PARA_COLUMNAS)
        .collect();
    let nombres: Vec<&str> = caben.iter().map(|v| v.nombre()).collect();
    let puesta = caben.iter().position(|v| *v == vista_de(s, l));
    let mut control = SegmentedControl::new(&nombres, puesta)
        .label(t!("Cómo se ve"))
        .icon_only(true);
    for (i, v) in caben.iter().enumerate() {
        control = control.icon(
            i,
            match v {
                Vista::Rejilla => &icons::REJILLA,
                Vista::Lista => &icons::LISTA,
                Vista::Columnas => &icons::COLUMNAS,
            },
        );
    }
    control
        .on_pick(move |s: &mut State, i, _: &mut Tx| {
            if let Some(v) = caben.get(i).copied() {
                // Las columnas llevan la suya aunque esté escondida: al salir de ellas no se abre sola.
                if s.preferencias.biblioteca.sin_ficha {
                    s.biblioteca.abierta = None;
                }
                biblioteca::gustar(s, |g| g.vista = v);
            }
        })
        .build(&l.k)
        .key("como-se-ve")
}

/// Qué parte se ve y en qué orden. Solo los que tienen algo detrás.
fn filtros(s: &State, l: &Lienzo) -> Option<El> {
    let b = &s.biblioteca;
    let hay = if b.sitio == Sitio::Adultos {
        b.cuentas.adultos
    } else {
        b.cuentas.todo
    };
    let hace_falta = b.cargada
        && !matches!(b.sitio, Sitio::Papelera | Sitio::Espacio | Sitio::Semana | Sitio::Compras)
        // Con poca cosa se ve todo de una vez.
        && (hay > POCAS || b.filtro != Filtro::Todo)
        && vista_de(s, l) != Vista::Columnas
        && b.dentro.is_none();
    if !hace_falta {
        return None;
    }
    let gustos = &s.preferencias.biblioteca;
    // Parecerse es de fotos.
    let suyas = (b.sitio == Sitio::Clase(Clase::Imagenes)).then_some(Filtro::Parecidas);
    let todos = Filtro::TODOS.into_iter().filter(|f| *f != Filtro::Todo);
    let fichas = todos.chain(suyas).map(|f| {
        let puesto = b.filtro == f;
        // Ninguna puesta es verlo todo: la que está puesta se quita pulsándola.
        let al_pulsar = if puesto { Filtro::Todo } else { f };
        let ficha = ficha_pulsable(l, f.nombre(), puesto)
            .key(format!("filtro-{}", f.nombre()))
            .on_press(move |s: &mut State| biblioteca::filtrar(s, al_pulsar));
        match f.explicado() {
            Some(que) => ficha.help(que),
            None => ficha,
        }
    });
    let orden = Button::new(crate::idioma::dicho(gustos.orden.nombre()))
        .icon(&icons::ORDENAR)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(|s: &mut State, tx: &mut Tx| {
            menus::abrir(s, Sobre::OrdenDeBiblioteca, "orden-biblioteca", tx);
        })
        .build(&l.k)
        .label(crate::idioma::dicho(tf!(
            "Ordenado por {}",
            formato::minuscula(gustos.orden.nombre())
        )))
        .key("orden-biblioteca");
    Some(
        row()
            .key("filtros-biblioteca")
            .w_full()
            .px(margen(l))
            .pb(10.0)
            .gap(8.0)
            .items_center()
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(6.0)
                    .role("group")
                    .label(t!("Qué se ve"))
                    .deslizar_de_lado()
                    .children(fichas),
            )
            .child(orden),
    )
}

/// El acento, apenas: lo elegido y lo que está puesto.
pub(super) fn suave(l: &Lienzo) -> Color {
    l.tk.accent.alpha(if l.tk.dark { 0.17 } else { 0.12 })
}

/// Una ficha que se pulsa. La puesta lleva la misma placa que una pestaña: el acento es de lo que se marca, no de lo
/// que se mira.
pub(super) fn ficha_pulsable(l: &Lienzo, nombre: &str, puesta: bool) -> El {
    let ficha = row()
        .role("button")
        .label(crate::idioma::dicho(nombre.to_owned()))
        .checked(puesta)
        .h(l.k.text_size(26.0))
        .px(11.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .press_scale(0.98)
        .child(
            text(nombre.to_owned())
                .font(l.k.ty.text_small_medium)
                .color(l.tk.tinta[usize::from(!puesta)]),
        );
    let ficha = super::piezas::anillo_por_dentro(l, ficha);
    if puesta {
        ficha.fill(l.tk.fill[2])
    } else {
        ficha.border(1.0, l.tk.line[1]).hover_fill(l.tk.fill[1])
    }
}

fn mirar_otra_vez(l: &Lienzo) -> El {
    Button::new(t!("Reintentar"))
        .on_press(|s: &mut State| {
            if let Some(obrero) = &s.biblioteca.obrero {
                obrero.mirar();
            }
            s.avisar(
                crate::state::Tono::Bien,
                t!("Mirando otra vez tus carpetas"),
            );
        })
        .build(&l.k)
        .label(t!("Volver a mirar tus carpetas"))
        .key("mirar-biblioteca")
}

/// Lo que se quiere ver y aún no se tiene: pulsar uno lo busca.
fn por_ver(s: &State, l: &Lienzo) -> Option<El> {
    let titulos = &s.preferencias.por_ver;
    if titulos.is_empty() || !crate::por_ver::se_mira(s) {
        return None;
    }
    let uno = |titulo: &String| {
        let (buscar, quitar) = (titulo.clone(), titulo.clone());
        row()
            .key(format!("por-ver-{titulo}"))
            .role("listitem")
            .gap(2.0)
            .items_center()
            .child(
                Button::new(crate::idioma::dicho(titulo.clone()))
                    .icon(&icons::LUPA)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut State| crate::runtime::buscar_texto(s, &buscar))
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!("Buscar {titulo}")))
                    .key("buscar-por-ver"),
            )
            .child(
                IconButton::new(&icons::QUITAR)
                    .variant(IconButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .dice_corto(
                        t!("Quitar de la lista"),
                        tf!("Quitar {titulo} de «Quiero ver»"),
                    )
                    .on_press(move |s: &mut State| crate::por_ver::olvidar(s, &quitar))
                    .build(&l.k)
                    .key("quitar-por-ver"),
            )
    };
    Some(
        col()
            .key("por-ver")
            .w_full()
            .px(margen(l))
            .pb(10.0)
            .gap(6.0)
            .child(
                text(t!("Aún no lo tienes"))
                    .role("heading")
                    .font(l.k.ty.text_small_medium)
                    .color(l.tk.tinta[1]),
            )
            .child(
                row()
                    .role("list")
                    .label(t!("Aún no lo tienes"))
                    .w_full()
                    .gap(8.0)
                    .flex_wrap()
                    .children(titulos.iter().take(A_LA_VISTA_POR_VER).map(uno)),
            ),
    )
}

/// Los que se enseñan de lo que aún no se tiene.
const A_LA_VISTA_POR_VER: usize = 40;

/// Lo que se ve puede no estar al día, y por qué.
fn sin_poder_mirar(s: &State, l: &Lienzo) -> Option<El> {
    let b = &s.biblioteca;
    let pieza = match (&b.indice_fallo, &b.sin_mirar) {
        (Some(motivo), _) if b.cargada => super::piezas::percance(
            l,
            "biblioteca-sin-leer",
            tf!("No se ha podido leer la lista, y esto puede haber cambiado: {motivo}"),
            [mirar_otra_vez(l)],
        ),
        (_, Some((carpeta, motivo))) => {
            let suya = carpeta.clone();
            let nombre = carpeta.file_name().unwrap_or_default().to_string_lossy();
            let abrir = Button::new(t!("Abrir la carpeta"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    crate::entregar::abrir_carpeta(s, &suya, tx);
                })
                .build(&l.k)
                .key("abrir-sin-mirar");
            super::piezas::percance(
                l,
                "carpeta-sin-mirar",
                tf!("No se ha podido mirar «{nombre}»: {motivo}"),
                [abrir, mirar_otra_vez(l)],
            )
        }
        _ => return None,
    };
    Some(el().w_full().px(margen(l)).child(pieza))
}

/// Lo que se ofrece una vez, donde se vería: de una en una, y con un no que vale para siempre.
struct Oferta {
    clave: &'static str,
    dicho: String,
    nota: String,
    /// Lo que pone en cada botón, y cómo se dice el de que no.
    si: &'static str,
    no: &'static str,
    contestar: fn(&mut State, bool),
}

fn oferta(s: &State) -> Option<Oferta> {
    use crate::biblioteca::{cerca, hechas};
    let en_todo = s.biblioteca.dentro.is_none()
        && matches!(s.biblioteca.sitio, Sitio::Todo | Sitio::Clase(_));
    let hallada = matches!(s.biblioteca.cerca, cerca::Cerca::Hallada(_));
    // Sin nada todavía, el botón de añadir una carpeta ya está en medio.
    if en_todo
        && (hallada || !vacia(s))
        && let Some((dicho, nota)) = cerca::dicho(&s.biblioteca.cerca)
    {
        return Some(Oferta {
            clave: "carpeta-cerca",
            dicho,
            nota,
            si: if hallada {
                t!("Añadirla")
            } else {
                t!("Buscar carpeta")
            },
            no: t!("No ofrecer esa carpeta"),
            contestar: cerca::contestar,
        });
    }
    if let Some(dicho) = crate::de_otras::se_ofrece(s) {
        return Some(Oferta {
            clave: "de-otras",
            dicho,
            nota: t!(
                "Por dónde ibas, lo que ya has visto y lo que subrayaste. Primero ves qué hay, y allí no se toca nada."
            )
            .to_owned(),
            si: t!("Ver qué hay"),
            no: t!("No traer nada de otras apps"),
            contestar: crate::de_otras::contestar,
        });
    }
    let suyas = hechas::se_ofrecen(s);
    if !suyas.is_empty() {
        return Some(Oferta {
            clave: "colecciones-hechas",
            dicho: hechas::dicho(suyas),
            nota: t!(
                "Cada una sale en el lateral, en el orden de su número. Los archivos no se mueven."
            )
            .to_owned(),
            si: if suyas.len() == 1 {
                t!("Crearla")
            } else {
                t!("Crearlas")
            },
            no: t!("No crear esas colecciones"),
            contestar: hechas::contestar,
        });
    }
    let dicho = match averiguar::se_ofrece(s)? {
        1 => t!("Tienes una serie o película sin su ficha").to_owned(),
        n => tf!(
            "Tienes {} series y películas sin su ficha",
            formato::cantidad(n as u64)
        ),
    };
    Some(Oferta {
        clave: "fichas",
        dicho,
        nota: t!("Con ella verás de qué va, quién sale y qué episodios te faltan. Se pregunta a Wikipedia, \
               Wikidata y TVmaze, y solo se manda el título: ni archivos, ni carpetas, ni lo de Adultos, ni lo que \
               pediste en privado.")
            .to_owned(),
        si: t!("Sí, buscarlas"),
        no: t!("No preguntar por lo que ya tenía"),
        contestar: averiguar::permitir_las_mias,
    })
}

fn ofrecer(s: &State, l: &Lienzo) -> Option<El> {
    let Oferta {
        clave,
        dicho,
        nota,
        si,
        no,
        contestar,
    } = oferta(s)?;
    let frase = col()
        .gap(4.0)
        .min_w(0.0)
        .child(
            text(dicho.clone())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap(),
        )
        .child(dato(l, nota).max_lines(0));
    let botones = row()
        .gap(8.0)
        .child(
            Button::new(t!("No"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| contestar(s, false))
                .build(&l.k)
                .label(crate::idioma::dicho(no))
                .key(format!("{clave}-no")),
        )
        .child(
            Button::new(crate::idioma::dicho(si))
                .skin(principal(&l.k, &l.tk))
                .on_press(move |s: &mut State| contestar(s, true))
                .build(&l.k)
                .key(format!("{clave}-si")),
        );
    let caja = if l.compacto {
        col().gap(10.0).child(frase.w_full()).child(botones)
    } else {
        row()
            .gap(16.0)
            .items_center()
            .child(frase.grow(1.0).flex_basis(0.0))
            .child(botones)
    };
    Some(
        el().w_full().px(margen(l)).pb(10.0).child(
            super::bloques::superficie(l)
                .key(format!("oferta-de-{clave}"))
                .role("group")
                .label(crate::idioma::dicho(dicho))
                .py(12.0)
                .child(caja.w_full()),
        ),
    )
}

/// Lo que va a llegar, con sus medidas.
fn hueso(s: &State, l: &Lienzo) -> El {
    match vista_de(s, l) {
        Vista::Rejilla => rejilla::hueso(s, l),
        Vista::Lista | Vista::Columnas => lista::hueso(l),
    }
}

/// Mientras se lee, el hueso de lo que va a salir: así nada salta al llegar.
fn leyendo(s: &State, l: &Lienzo) -> El {
    let hueso = hueso(s, l);
    // Encima van a ir los filtros: sin su hueco, todo bajaría un renglón al llegar.
    let con_filtros = vista_de(s, l) != Vista::Columnas
        && !matches!(
            s.biblioteca.sitio,
            Sitio::Papelera | Sitio::Espacio | Sitio::Semana | Sitio::Compras
        );
    let filtros = con_filtros.then(|| {
        row()
            .key("filtros-por-llegar")
            .w_full()
            .px(margen(l))
            .pb(10.0)
            .gap(6.0)
            .a11y_hidden()
            .clip_x()
            .children([82.0, 74.0, 104.0, 98.0, 96.0].map(|ancho| {
                Skeleton::new()
                    .width(l.k.text_size(ancho))
                    .height(l.k.text_size(26.0))
                    .radius(l.tk.r_ctl)
                    .build(&l.k)
            }))
    });
    col()
        .key("biblioteca-leyendo")
        .role("status")
        .label(t!("Abriendo tu Biblioteca"))
        .w_full()
        .h_full()
        .clip_rounded(0.0)
        .children(filtros)
        // En la lista, además, los nombres de las columnas.
        .children((vista_de(s, l) == Vista::Lista).then(|| el().h(l.k.text_size(28.0))))
        .child(el().w_full().pt(ARRIBA).child(hueso))
        .child(tarda(s, l, t!("Abriendo tu Biblioteca")))
}

/// Lo que no sale aquí, al pie: cuánto y dónde. Pulsarlo lleva a ello.
fn lo_de_aparte(s: &State, l: &Lienzo) -> Option<El> {
    let hay = aparte::lo_que_no_sale(s);
    if hay.is_empty() || vacia(s) {
        return None;
    }
    let sitios = hay.into_iter().enumerate().map(|(i, (que, n))| {
        let dicho = que.dicho(n);
        row()
            .key(format!("aparte-{i}"))
            .role("button")
            .label(crate::idioma::dicho(tf!(
                "Ver lo que no sale aquí: {dicho}"
            )))
            .h(l.k.text_size(24.0))
            .px(8.0)
            .items_center()
            .radius(l.tk.r_ctl)
            .hover_fill(l.tk.fill[1])
            .press_scale(0.98)
            .on_press(move |s: &mut State| que.abrir(s))
            .child(
                text(dicho)
                    .font(l.k.ty.text_small_medium)
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[1]),
            )
    });
    Some(
        row()
            .key("lo-de-aparte")
            .role("group")
            .label(t!("Lo que no sale aquí"))
            .w_full()
            .px(margen(l))
            .py(6.0)
            .gap(2.0)
            .items_center()
            .deslizar_de_lado()
            .child(dato(l, t!("No salen aquí")).color(l.tk.tinta[2]).pr(4.0))
            .children(sitios),
    )
}

/// Nada a la vista, y sin embargo hay: se dice dónde, que no parezca perdido.
fn todo_aparte(s: &State, l: &Lienzo, hay: Vec<(Aparte, usize)>) -> El {
    let botones = hay.into_iter().enumerate().map(|(i, (que, n))| {
        let mut boton =
            Button::new(crate::idioma::dicho(que.dicho(n))).control_size(ControlSize::Large);
        if i == 0 {
            boton = boton.skin(principal(&l.k, &l.tk));
        }
        boton
            .on_press(move |s: &mut State| que.abrir(s))
            .build(&l.k)
            .key(format!("ver-aparte-{i}"))
    });
    let carpeta = Button::new(t!("Añadir una carpeta…"))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .icon(&icons::CARPETA)
        .on_press(acciones::elegir_carpeta)
        .build(&l.k)
        .key("anadir-carpeta");
    super::piezas::vacio(
        s,
        l,
        t!("Lo que tienes está en otro apartado"),
        t!("Por eso aquí no sale nada. Lo demás que descargues o añadas aparecerá solo."),
        Some(
            col()
                .gap(8.0)
                .items_center()
                .children(botones)
                .child(carpeta),
        ),
    )
}

fn sin_nada(s: &State, l: &Lienzo) -> El {
    let hay = aparte::lo_que_no_sale(s);
    if !hay.is_empty() {
        return todo_aparte(s, l, hay);
    }
    let boton = Button::new(t!("Añadir una carpeta…"))
        .control_size(ControlSize::Large)
        .skin(principal(&l.k, &l.tk))
        .icon(&icons::CARPETA)
        .on_press(acciones::elegir_carpeta)
        .build(&l.k)
        .key("anadir-carpeta");
    let buscar = Button::new(t!("Buscar algo"))
        .control_size(ControlSize::Large)
        .on_press(|s: &mut State| s.ir_a(crate::state::Pantalla::Buscar))
        .build(&l.k)
        .key("ir-a-buscar");
    let servidor = Button::new(t!("Tengo un Jellyfin o un Emby"))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .on_press(crate::servidores::anadir)
        .build(&l.k)
        .key("anadir-servidor");
    let compras = crate::compras::se_ofrece(s).then(|| {
        Button::new(t!("Tus compras en itch.io"))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Large)
            .on_press(crate::compras::ir)
            .build(&l.k)
            .key("ir-a-compras")
    });
    let botones = if l.compacto { col() } else { row() };
    super::piezas::vacio(
        s,
        l,
        t!("Aquí estará todo lo tuyo"),
        t!(
            "Lo que descargues aparece solo. Si ya tienes películas, música, libros o cómics en este Mac, \
         añade su carpeta: se ven aquí y siguen donde están."
        ),
        Some(
            botones
                .flex_wrap()
                .justify_center()
                .gap(8.0)
                .items_center()
                .child(boton)
                .child(buscar)
                .child(servidor)
                .children(compras),
        ),
    )
}

/// La sección tapada, con cómo abrirla.
fn con_candado(s: &State, l: &Lienzo) -> El {
    super::piezas::vacio(
        s,
        l,
        t!("Esto está guardado con Touch ID"),
        t!("Si no puedes usarlo, vale la contraseña del Mac."),
        Some(
            Button::new(t!("Ver"))
                .control_size(ControlSize::Large)
                .on_press(|s: &mut State| crate::candado::pedir(s, crate::candado::Para::Ver))
                .build(&l.k)
                .key("abrir-candado"),
        ),
    )
}

/// Hay cosas, pero ninguna como se pide.
fn nada_asi(s: &State, l: &Lienzo) -> El {
    let b = &s.biblioteca;
    let buscado = b.buscar.text.trim();
    let filtrado = b.filtro != Filtro::Todo || !buscado.is_empty();
    let (titulo, explicacion) = match &b.sitio {
        _ if !buscado.is_empty() => (
            tf!("Nada se llama como «{buscado}»"),
            t!(
                "Se busca en el título, quién lo hizo, el archivo y sus etiquetas. También vale «de los 80 sin ver» o «más de 4 GB»."
            ),
        ),
        _ if filtrado => (
            tf!("Nada en «{}»", b.filtro.nombre()),
            t!("Prueba con otro filtro o míralo todo."),
        ),
        Sitio::Favoritos => (
            t!("Aún no tienes favoritos").to_owned(),
            t!(
                "Marca lo que quieras tener a mano con ⌘L, desde su menú o arrastrándolo hasta aquí."
            ),
        ),
        Sitio::Coleccion(_) => (
            t!("Esta colección está vacía").to_owned(),
            t!("Arrastra aquí lo que quieras juntar. Los archivos no se mueven de su carpeta."),
        ),
        _ => (
            t!("Aquí no hay nada todavía").to_owned(),
            t!("Lo que descargues o añadas de esta clase aparecerá solo."),
        ),
    };
    let salida = if filtrado {
        Button::new(t!("Verlo todo")).on_press(biblioteca::quitar_filtros)
    } else {
        Button::new(t!("Ir a toda la Biblioteca"))
            .on_press(|s: &mut State| biblioteca::ir(s, Sitio::Todo))
    };
    super::piezas::vacio(
        s,
        l,
        &titulo,
        explicacion,
        Some(
            salida
                .control_size(ControlSize::Large)
                .build(&l.k)
                .key("salida-biblioteca"),
        ),
    )
}

/// La barra de vidrio con lo que se puede hacer con lo elegido.
fn barra_de_elegidas(s: &State, l: &Lienzo) -> Option<El> {
    if !al_lado::con_barra(s) {
        return None;
    }
    let b = &s.biblioteca;
    let v = &l.en_vidrio();
    let ids = b.elegidos();
    let bytes: u64 = ids
        .iter()
        .filter_map(|id| b.ficha(*id))
        .map(|f| f.e.tamano)
        .sum();
    let estrecha = l.panel < 700.0 || al_lado::a_la_vista(s) && l.panel < 1000.0;
    let boton = |que: Que, nombre: &'static str, icono: &'static rune::Icon| {
        let hacer = move |s: &mut State, tx: &mut Tx| {
            let ids = s.biblioteca.elegidos();
            acciones::hacer(s, &ids, que, tx);
            if crate::musica::en_su_seccion(s) {
                crate::musica::favoritas_al_dia(s);
            }
        };
        if estrecha {
            IconButton::new(icono)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .dice(nombre)
                .on_press(hacer)
                .build(&v.k)
        } else {
            Button::new(crate::idioma::dicho(nombre))
                .icon(icono)
                .variant(ButtonVariant::Ghost)
                .on_press(hacer)
                .build(&v.k)
        }
        .key(format!("barra-{}", que.clave()))
    };
    let mas = IconButton::new(&icons::MAS_OPCIONES)
        .variant(IconButtonVariant::Ghost)
        .dice(t!("Más opciones para lo elegido"))
        .on_press(|s: &mut State, tx: &mut Tx| {
            if crate::musica::en_su_seccion(s) {
                // El suyo lleva además lo de la música: la cola, las listas y sus datos.
                let suyas = s.musica.vista.elegidas.iter().cloned().collect();
                let sobre = super::musica::DeMusica::Canciones(suyas);
                return menus::abrir(s, Sobre::Musica(sobre), "barra-mas", tx);
            }
            let ids = s.biblioteca.elegidos();
            acciones::abrir_menu(s, ids, "barra-mas", tx);
        })
        .build(&v.k)
        .key("barra-mas");
    let soltar = IconButton::new(&icons::QUITAR)
        .variant(IconButtonVariant::GhostMuted)
        .dice(t!("Soltar lo elegido (Esc)"))
        .on_press(|s: &mut State| {
            biblioteca::soltar(s);
        })
        .build(&v.k)
        .key("barra-soltar");
    // En estrecho su botón no cabe arriba: a la ficha se va desde aquí, y de una sola, que de varias no hay.
    let ficha = (l.compacto && b.elegidas.len() == 1).then(|| {
        IconButton::new(&icons::FICHA_AL_LADO)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Large)
            .dice(t!("Ver la ficha (⌘I)"))
            .on_press(|s: &mut State, tx: &mut Tx| al_lado::abrir(s, tx))
            .build(&v.k)
            .key("barra-ficha-suya")
    });
    let cuenta = match (estrecha, ids.len()) {
        (true, n) => formato::cantidad(n as u64),
        (false, 1) => tf!("1 elegido · {}", formato::tamano(bytes)),
        (false, n) => tf!(
            "{} elegidos · {}",
            formato::cantidad(n as u64),
            formato::tamano(bytes)
        ),
    };
    let barra = cristal(
        v,
        row()
            .h(46.0)
            .pl(16.0)
            .pr(8.0)
            .gap(4.0)
            .items_center()
            .child(
                text(cuenta)
                    .key("barra-cuenta")
                    .font(v.k.ty.ui_medium)
                    .font_features([(*b"tnum", 1)])
                    .color(v.tk.tinta[0])
                    .pr(8.0),
            )
            .children(ficha)
            .child(boton(Que::Coleccion, t!("Colección"), &icons::COLECCION))
            .child(boton(Que::Favorito, t!("Favorito"), &icons::FAVORITO))
            .child(boton(Que::Enviar, t!("Enviar"), &icons::COMPARTIR))
            .child(
                // En el lateral hay otro «Papelera», que es el sitio: quien no ve la pantalla solo tiene el nombre.
                boton(Que::Papelera, t!("Papelera"), &icons::PAPELERA)
                    .label(t!("Mover lo elegido a la Papelera")),
            )
            .child(mas)
            .child(soltar),
    )
    .role("toolbar")
    .label(t!("Lo elegido"));
    Some(por_turnos(
        row()
            .key("barra-elegidas")
            .pin(Some(0.0), None, Some(0.0), Some(18.0))
            .justify_center()
            .child(barra),
        Turno::Aupa,
        true,
    ))
}

/// Lo que hay que saber antes de pulsarla: que no está, que no se fía nadie, que está en la nube. Nada si se
/// abre sin más.
pub(crate) fn pega(
    s: &State,
    filas: &HashMap<String, Fila>,
    f: &Ficha,
) -> Option<(&'static rune::Icon, String)> {
    let fila = biblioteca::fila_de(filas, &f.e);
    match biblioteca::donde(s, fila, &f.e) {
        Donde::DiscoFuera(disco) => return Some((&icons::ALERTA, tf!("Conecta «{disco}»"))),
        Donde::Falta => return Some((&icons::ALERTA, t!("No está en su sitio").to_owned())),
        Donde::EnLaNube => return Some((&icons::NUBE, t!("En iCloud").to_owned())),
        Donde::Aqui | Donde::EnServidor(_) => {}
    }
    match biblioteca::acceso(s, fila, &f.e) {
        Acceso::Libre => None,
        Acceso::ConCuidado => Some((&icons::ALERTA, t!("Sin garantías").to_owned())),
        Acceso::No if biblioteca::es_malo(s, fila, &f.e) => {
            Some((&icons::ALERTA, t!("Con malware").to_owned()))
        }
        Acceso::No => Some((&icons::RELOJ, t!("Analizándose").to_owned())),
    }
}

/// «En Salón»: está en un servidor de casa. No es una pega, que se abre igual: solo dice dónde.
pub(super) fn en_que_servidor(s: &State, e: &Entrada) -> Option<String> {
    let mut suyas = s.biblioteca.suyas(e);
    let primera = suyas.next().filter(|f| f.de_servidor())?;
    // De una serie que también está aquí no se dice.
    if !suyas.all(Ficha::de_servidor) {
        return None;
    }
    let nombre = crate::servidores::nombre_de(s, &primera.e.ruta)?;
    Some(tf!("En {nombre}"))
}

/// «8 capítulos»; de una película, «2 copias».
pub(super) fn cuantos_trae(e: &Entrada) -> String {
    if e.clase == Clase::Peliculas {
        return tf!("{} copias", formato::cantidad(e.ids.len() as u64));
    }
    e.clase.cuenta(e.ids.len())
}

/// «Película · MKV · 8,4 GB», o «8 capítulos · 14 GB».
pub(super) fn resumen(b: &biblioteca::Biblioteca, e: &Entrada, con_clase: bool) -> String {
    let tamano = formato::tamano(e.tamano);
    if e.junta() {
        return format!("{} · {tamano}", cuantos_trae(e));
    }
    let formato = b.ficha(e.ids[0]).map_or_else(String::new, Ficha::formato);
    if con_clase {
        format!("{} · {formato} · {tamano}", e.clase.uno())
    } else {
        format!("{formato} · {tamano}")
    }
}

/// Lo que se lleva la ola, deshaciéndose; lo demás, como está. `x`, desde el borde de la lista, si se sabe.
pub(super) fn con_la_ola(s: &State, l: &Lienzo, pieza: El, ids: &[i64], x: Option<f32>) -> El {
    let pieza = super::piezas::apagada(pieza, s.yendose.se_van(ids));
    let suya = s.tsunami.se_lleva(ids);
    let esquina = suya.as_ref().and_then(|_| {
        s.tsunami
            .esquina(ids.iter().map(|id| crate::tsunami::de_la_biblioteca(*id)))
    });
    super::tsunami::arrastrar(s, l, pieza, suya, x, esquina, true)
}

/// Lo que dura, para elegir qué ver: es lo que se pregunta, y no en qué formato está. Nada si son varias. De una película o un vídeo,
/// si no se sabe o se está mirando lo que ocupa cada cosa, solo lo que ocupa: su formato en ese sitio no dice nada.
fn con_lo_que_dura(s: &State, e: &Entrada, con_clase: bool) -> Option<String> {
    let b = &s.biblioteca;
    let por_tamano =
        s.preferencias.biblioteca.orden == biblioteca::Orden::Tamano || b.filtro == Filtro::Grande;
    if e.junta() {
        return None;
    }
    let ficha = b.ficha(e.ids[0])?;
    let dura = biblioteca::dura(s, ficha).filter(|_| !por_tamano);
    let Some(dura) = dura.map(formato::duracion) else {
        let ocupa = formato::tamano(e.tamano);
        return matches!(e.clase, Clase::Peliculas | Clase::Videos).then(|| {
            if con_clase {
                format!("{} · {ocupa}", e.clase.uno())
            } else {
                ocupa
            }
        });
    };
    Some(if con_clase {
        format!("{} · {dura}", e.clase.uno())
    } else {
        format!("{dura} · {}", formato::tamano(e.tamano))
    })
}

/// Lo que hacen los gestos de una casilla, igual en la rejilla y en la lista.
pub(super) fn con_gestos(casilla: El, i: usize, clave: &str, junta: bool) -> El {
    let (abrir, menu, arrastrar) = (clave.to_owned(), clave.to_owned(), clave.to_owned());
    casilla
        .focusable(false)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            let mods = tx.mods();
            let toque = if mods.shift {
                Toque::Hasta
            } else if mods.cmd {
                Toque::Suma
            } else {
                Toque::Sola
            };
            tocar_a_la_vista(s, i, toque, tx);
        })
        .on_double_press(move |s: &mut State, tx: &mut Tx| {
            abrir_entrada(s, &abrir, junta, tx);
        })
        .on_secondary_press(move |s: &mut State, donde, tx: &mut Tx| {
            // Sobre una de las elegidas, el menú es de todas.
            if !s.biblioteca.elegidas.contains(&menu) {
                al_lado::pulsar(s, i, Toque::Sola, tx);
            }
            let ids = s.biblioteca.elegidos();
            acciones::abrir_menu(s, ids, donde, tx);
        })
        .drag_out(move |s: &State| {
            let b = &s.biblioteca;
            if b.elegidas.contains(&arrastrar) {
                return acciones::arrastre(s, &b.elegidos());
            }
            acciones::arrastre(s, &b.entrada(&arrastrar)?.ids)
        })
}

/// Dos pulsaciones: un disco o una temporada se abren para ver lo que traen; lo demás, se abre.
pub(super) fn abrir_entrada(s: &mut State, clave: &str, junta: bool, tx: &mut Tx) {
    let Some((clase, ids)) = s
        .biblioteca
        .entrada(clave)
        .map(|e| (e.clase, e.ids.clone()))
    else {
        return;
    };
    // Las copias de una película son la misma: se abre la mejor.
    if junta && clase != Clase::Peliculas {
        biblioteca::entrar(s, clave);
    } else {
        acciones::abrir(s, &ids[..1], tx);
    }
}

/// El aire de debajo de la última fila: lo que se pueda hacer con lo elegido flota sobre él.
fn abajo(s: &State) -> f32 {
    if al_lado::con_barra(s) { BARRA } else { 24.0 }
}

/// La lista o la rejilla: una sola parada del tabulador, que se recorre con las flechas.
pub(super) fn que_se_recorre(s: &State, l: &Lienzo, dentro: El) -> El {
    let izquierda = margen(l);
    let bajado = Rc::clone(&s.biblioteca.bajado);
    // Por cuál va el teclado: es lo que dice VoiceOver al moverse.
    let b = &s.biblioteca;
    let actual = match b.entradas.get(b.actual) {
        Some(e) if !b.elegidas.is_empty() => e.clave.clone(),
        _ => String::new(),
    };
    let marco = s.biblioteca.marco.as_ref().and_then(|m| {
        let [x0, y0, x1, y1] = m.cuadro();
        // Una pulsación suelta no llega a dibujar nada.
        (x1 - x0 > 3.0 || y1 - y0 > 3.0).then(|| {
            el().absolute(x0, y0)
                .w(x1 - x0)
                .h(y1 - y0)
                .radius(3.0)
                .inert()
                .fill(l.tk.accent.alpha(0.12))
                .border(1.0, l.tk.accent.alpha(0.7))
        })
    });
    let caja = col()
        .key(LISTA)
        .role("listbox")
        .label(crate::idioma::dicho(titulo(s)))
        .w_full()
        .h_full()
        .px(izquierda)
        .pt(ARRIBA)
        .pb(abajo(s))
        .on_key(tecla)
        .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
            // En puntos de lo que se desplaza, para que el marco no se mueva al bajar.
            let bajado = s.biblioteca.bajado.get();
            let a_dentro = |x: f32, y: f32| (x - izquierda, y - ARRIBA + bajado);
            match d.phase {
                Phase::Down => {
                    let mods = tx.mods();
                    biblioteca::empezar_marco(s, a_dentro(d.x, d.y), mods.shift || mods.cmd);
                    tx.focus(LISTA, false);
                }
                Phase::Move => {
                    biblioteca::enmarcar(s, a_dentro(d.x, d.y));
                    // Cerca de un borde, sigue por ahí.
                    if d.y < BORDE || d.y > d.h - BORDE {
                        let actual = s.biblioteca.actual;
                        if let Some(e) = s.biblioteca.entradas.get(actual) {
                            tx.scroll_into_view_in(LISTA, e.clave.clone());
                        }
                    }
                }
                Phase::Up => {
                    s.biblioteca.marco = None;
                    al_lado::asentar(s, tx);
                }
            }
        })
        // Detrás de los gestos: ponerlos le quita el teclado.
        .focusable(true)
        .active_descendant(actual)
        .deslizar(l)
        .chain_scroll_offset(move |p| bajado.set(p.offset[1]))
        .child(el().w_full().child(dentro).children(marco));
    s.recogida.sigue(caja)
}

/// Las teclas con la lista delante. Las del Finder.
fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    use rune::Key;
    // A mitad de un nombre, el espacio es del nombre y no enseña nada.
    if let Key::Text(t) = &ev.key
        && se_teclea(s, t)
        && !ev.mods.cmd
        && !ev.mods.ctrl
    {
        if let Some(i) = biblioteca::teclear(s, t) {
            al_lado::asentar(s, tx);
            if let Some(e) = s.biblioteca.entradas.get(i) {
                tx.scroll_into_view_in(LISTA, e.clave.clone());
            }
        }
        return true;
    }
    if let Some(que) = acciones::de_tecla(s, ev) {
        return hacer_con_lo_elegido(s, Some(que), tx);
    }
    let por_fila = isize::try_from(s.biblioteca.por_fila.get().max(1)).unwrap_or(1);
    let pasos = match &ev.key {
        // ⌘↓ abre, como en el Finder.
        Key::Down if ev.mods.cmd => return hacer_con_lo_elegido(s, None, tx),
        Key::Up if ev.mods.cmd && s.biblioteca.dentro.is_some() => {
            biblioteca::volver(s);
            return true;
        }
        Key::Up => -por_fila,
        Key::Down => por_fila,
        Key::Left if por_fila > 1 => -1,
        Key::Right if por_fila > 1 => 1,
        Key::Home => isize::MIN,
        Key::End => isize::MAX,
        Key::PageUp => -por_fila * 4,
        Key::PageDown => por_fila * 4,
        Key::Escape => {
            if al_lado::escapar(s) {
                return true;
            }
            if s.biblioteca.dentro.is_some() {
                biblioteca::volver(s);
                return true;
            }
            return false;
        }
        // Las estrellas, con su número; el cero las quita.
        Key::Text(t) if !ev.mods.cmd && matches!(t.as_str(), "0" | "1" | "2" | "3" | "4" | "5") => {
            let ids = s.biblioteca.elegidos();
            if ids.is_empty() {
                return false;
            }
            biblioteca::corregir::puntuar(s, &ids, t.parse().unwrap_or(0));
            return true;
        }
        _ => return false,
    };
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        return false;
    }
    if let Some(i) = biblioteca::mover(s, pasos, ev.mods.shift) {
        al_lado::asentar(s, tx);
        if let Some(e) = s.biblioteca.entradas.get(i) {
            tx.scroll_into_view_in(LISTA, e.clave.clone());
        }
    }
    true
}

/// Una letra empieza un nombre. Los números puntúan y el espacio enseña, salvo a mitad de uno.
pub(super) fn se_teclea(s: &State, t: &str) -> bool {
    let todo = |vale: fn(char) -> bool| !t.is_empty() && t.chars().all(vale);
    todo(char::is_alphabetic)
        || biblioteca::tecleando(s) && todo(|c| c.is_alphanumeric() || c == ' ')
}

/// Los atajos con ⌘ de la Biblioteca, estén donde estén el teclado y el ratón dentro de ella.
pub fn atajos(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.dialogo.is_some() || super::tapada(s) {
        return false;
    }
    let que = match () {
        // También con el teclado en otro sitio: lo primero que se cierra es la ficha.
        () if matches!(ev.key, rune::Key::Escape)
            && (s.biblioteca.abierta.is_some()
                || crate::musica::en_su_seccion(s) && !s.biblioteca.elegidas.is_empty()) =>
        {
            return al_lado::escapar(s);
        }
        () if ev.is_command('i') => {
            al_lado::alternar(s, tx);
            return true;
        }
        () if ev.is_command('o') => None,
        // La vista rápida, también como en el Finder.
        () if ev.is_command('y') => Some(Que::Mirar),
        // Las que llevan ⌘ valen con el teclado en cualquier sitio de ella; al escribir, no borran nada.
        () if ev.mods.cmd && ev.key != rune::Key::Backspace => match acciones::de_tecla(s, ev) {
            Some(que) => Some(que),
            None => return de_toda_la_biblioteca(s, ev, tx),
        },
        () if crate::musica::en_su_seccion(s) => return super::musica::teclear(s, ev, tx),
        () => return false,
    };
    hacer_con_lo_elegido(s, que, tx)
}

fn de_toda_la_biblioteca(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match () {
        // Escribiendo, ⌘Z es del texto, aunque ya no quede nada que deshacer en él.
        () if ev.is_command('z') && !ev.mods.shift && !tx.text_focused() => {
            acciones::deshacer_lo_ultimo(s);
            true
        }
        () if ev.is_command('a') && crate::musica::en_su_seccion(s) => {
            !tx.text_focused() && al_lado::elegir_todas_las_canciones(s)
        }
        () if ev.is_command('a') => {
            biblioteca::elegir_todo(s);
            true
        }
        () => false,
    }
}

/// La imagen de algo de la Biblioteca, si ya se tiene. La que falta y se puede traer, se pide.
pub(crate) fn puntos_de(s: &State, f: &Ficha, limpia: bool) -> Option<Pixels> {
    // Fuera se puede decir cómo se llama lo de adultos; su imagen no sale nunca.
    if f.adulta {
        return None;
    }
    match foto_de(s, f.l.clase, f, limpia) {
        Foto::Lista(puntos, _) => Some(puntos.pixels().clone()),
        Foto::No | Foto::Espera | Foto::Soltada(_) => None,
    }
}

/// ¿Tiene imagen? También si ahora está cerrada, que se abre al pedirla.
pub(crate) fn tiene_portada(s: &State, f: &Ficha, limpia: bool) -> bool {
    let suya = || foto_de(s, f.l.clase, f, limpia);
    !f.adulta && matches!(suya(), Foto::Lista(..) | Foto::Soltada(_))
}

/// Su portada como en la rejilla, para el móvil. Nada si aún se está componiendo; con `sin_esperar`, si su imagen
/// tarda, vale lo que dice su título.
pub(crate) fn suelta_de(
    s: &State,
    f: &Ficha,
    titulo: &str,
    alto: f32,
    sin_esperar: bool,
) -> Option<super::portadas::Suelta> {
    let foto = match foto_de(s, f.l.clase, f, true) {
        Foto::Espera if sin_esperar => Foto::No,
        foto => foto,
    };
    let mut obra = f.l.clase.obra(titulo);
    let entero = f.e.ruta.to_string_lossy();
    if f.adulta {
        obra.clase = undaload_estampas::Clase::Adultos;
        // Si llega hasta aquí, allí se lee su título.
        obra = crate::estampas::con_su_ambiente(obra, &entero);
    }
    super::portadas::suelta(s, &obra, foto, alto)
}

fn hacer_con_lo_elegido(s: &mut State, que: Option<Que>, tx: &mut Tx) -> bool {
    let ids = s.biblioteca.elegidos();
    if ids.is_empty() {
        return false;
    }
    match que {
        Some(Que::Mirar) if ids.len() > 1 => {
            // De varias, la que tiene el teclado.
            let actual = s.biblioteca.entradas.get(s.biblioteca.actual);
            if let Some(id) = actual.and_then(|e| e.ids.first().copied()) {
                acciones::hacer(s, &[id], Que::Mirar, tx);
            }
        }
        Some(que) => {
            acciones::hacer(s, &ids, que, tx);
            if crate::musica::en_su_seccion(s) {
                crate::musica::favoritas_al_dia(s);
            }
        }
        // Una canción no está en la lista de la Biblioteca, que lleva su disco: se abre ella.
        None if crate::musica::en_su_seccion(s) => acciones::abrir(s, &ids, tx),
        None => {
            let unica = s.biblioteca.elegidas.first().cloned();
            if let Some(clave) = unica.filter(|_| s.biblioteca.elegidas.len() == 1) {
                let junta = clave.starts_with("g:");
                abrir_entrada(s, &clave, junta, tx);
            } else {
                acciones::abrir(s, &ids, tx);
            }
        }
    }
    true
}

/// La casilla de elegir, en una esquina. Se ve al señalar o si ya hay algo elegido.
pub(super) fn casilla(l: &Lienzo, i: usize, puesta: bool, fija: bool, hueca: bool) -> El {
    casilla_de(l, puesta, fija, hueca, move |s, toque, tx| {
        tocar_a_la_vista(s, i, toque, tx);
    })
}

/// Elige con el ratón o el dedo. La barra de lo elegido acorta la lista: la que se acaba de sumar no se queda detrás.
/// Con una sola no se mueve nada hasta saber que no era la primera de dos pulsaciones.
fn tocar_a_la_vista(s: &mut State, i: usize, toque: Toque, tx: &mut Tx) {
    al_lado::pulsar(s, i, toque, tx);
    tx.focus(LISTA, false);
    let b = &s.biblioteca;
    if let Some(e) = b.entradas.get(i)
        && toque != Toque::Sola
        && b.elegidas.contains(&e.clave)
    {
        tx.scroll_into_view_in(LISTA, e.clave.clone());
    }
}

/// La misma, para cualquier lista: `tocar` recibe cómo se ha pulsado. Sobre un dibujo lleva fondo; en una fila va hueca.
pub(super) fn casilla_de(
    l: &Lienzo,
    puesta: bool,
    fija: bool,
    hueca: bool,
    tocar: impl Fn(&mut State, Toque, &mut Tx) + 'static,
) -> El {
    let caja = el()
        .w(l.dibujo(18.0))
        .h(l.dibujo(18.0))
        .radius(5.0)
        .center()
        .fill(if puesta {
            l.tk.accent_fill
        } else {
            l.tk.bg[1].alpha(if hueca { 0.0 } else { 0.72 })
        })
        .border(
            1.0,
            if puesta {
                l.tk.accent_fill
            } else {
                l.tk.tinta[2]
            },
        )
        .children(puesta.then(|| icon(&icons::HECHO, l.dibujo(13.0)).color(Color::WHITE)));
    // El blanco del dedo es mayor que el dibujo.
    let casilla = el()
        .key("casilla")
        .w(28.0)
        .h(28.0)
        .center()
        // Con el teclado y con VoiceOver se elige la propia portada: esto es solo para el ratón.
        .a11y_hidden()
        .on_background_press(move |s: &mut State, tx: &mut Tx| {
            let toque = if tx.mods().shift {
                Toque::Hasta
            } else {
                Toque::Suma
            };
            tocar(s, toque, tx);
        })
        .child(caja);
    if fija {
        casilla
    } else {
        casilla.group_opacity(0.0, 1.0)
    }
}

/// Lo que mide de alto con la letra normal.
pub(super) const PLACA: f32 = 20.0;

/// Un dato corto sobre una portada.
pub(super) fn placa(
    l: &Lienzo,
    dicho: &str,
    icono: Option<&'static rune::Icon>,
    color: Color,
) -> El {
    row()
        .h(l.k.text_size(PLACA))
        .px(6.0)
        .gap(4.0)
        .items_center()
        .min_w(0.0)
        .radius(l.tk.r_chip)
        .fill(l.tk.bg[1].alpha(l.tk.velo(0.82)))
        .children(icono.map(|i| icon(i, l.dibujo(12.0)).color(color)))
        .child(
            text(dicho.to_owned())
                .font(l.k.text(TextStyle::new(10.5, 600.0)))
                .color(color)
                .align(Align::Start)
                .truncate(),
        )
}

/// La raya de lo que se lleva.
pub(super) fn raya(l: &Lienzo, avance: f32, ancho: f32) -> El {
    el().w(ancho)
        .h(3.0)
        .radius(1.5)
        .fill(l.tk.tinta[0].alpha(0.22))
        .clip_rounded(1.5)
        .child(
            el().h_full()
                .w((ancho * avance.clamp(0.0, 1.0)).max(3.0))
                .radius(1.5)
                .fill(l.tk.accent),
        )
}

/// La portada de una entrada: su imagen pasada a puntos o, si no la hay, lo que dice su título. `limpia` dice que
/// se puede abrir ahora: ni a medias, ni sin analizar, ni en la nube. Al señalarla se ve la imagen de verdad.
pub(super) fn portada_de(
    s: &State,
    l: &Lienzo,
    e: &Entrada,
    limpia: bool,
    medidas: [f32; 2],
    radio: f32,
) -> El {
    let ficha = s.biblioteca.ficha(e.ids[0]);
    let foto = ficha.map_or(Foto::No, |f| foto_de(s, e.clase, f, limpia));
    // En su sección, lo de adultos sigue como estaba: con su imagen o sin nada que contar.
    if let (Foto::Lista(puntos, numero), true) = (foto, ficha.is_some_and(|f| f.adulta)) {
        s.caratulas.se_ve_en_color(numero);
        return el()
            .key("portada")
            .w(medidas[0])
            .h(medidas[1])
            .radius(radio)
            .clip_rounded(radio)
            .a11y_hidden()
            .pixels_fit(puntos.pixels(), rune::SurfaceFit::Fill);
    }
    let mut obra = e.clase.obra(&e.titulo);
    if let Some(f) = ficha.filter(|f| f.adulta) {
        obra.clase = undaload_estampas::Clase::Adultos;
        // Donde se lee su título, su ambiente; en cualquier otro sitio, la de todas.
        if crate::adultos::se_lee_su_titulo(s) {
            // El nombre del archivo, entero: el título ya viene sin lo que sobra, y ahí puede estar lo que lo aparta.
            let entero = f.e.ruta.to_string_lossy();
            obra = crate::estampas::con_su_ambiente(obra, &entero);
        }
    }
    let tema = super::portadas::Tema {
        foto,
        ..super::portadas::Tema::de(obra, &e.clave)
    };
    super::portadas::portada(s, l, tema, medidas, radio)
}

/// Como [`portada_de`], y al señalarla pasa por los momentos del vídeo.
fn portada_que_se_hojea(
    s: &State,
    l: &Lienzo,
    e: &Entrada,
    limpia: bool,
    medidas: [f32; 2],
    radio: f32,
    donde: &'static str,
) -> El {
    let pieza = portada_de(s, l, e, limpia, medidas, radio);
    super::hojear::portada(s, l, pieza, se_hojea(s, e), donde, medidas, radio)
}

/// De una entrada, el vídeo que se hojea al señalarla: el suyo o, si son varios, el primero.
fn se_hojea(s: &State, e: &Entrada) -> Option<crate::hojear::Cual> {
    let f = s.biblioteca.ficha(*e.ids.first()?)?;
    crate::hojear::se_hojea(s, f).then_some(crate::hojear::Cual::Suyo(f.e.id))
}

/// La de algo suyo, para la cabecera de su menú y para lo que se sigue.
pub(in crate::vista) fn miniatura_de(
    s: &State,
    l: &Lienzo,
    id: i64,
    medidas: [f32; 2],
) -> Option<El> {
    let f = s.biblioteca.ficha(id)?;
    let fila = f.e.descarga.as_deref().and_then(|d| s.fila_por_id(d));
    let limpia = biblioteca::acceso(s, fila.as_ref(), &f.e) == Acceso::Libre;
    let mut obra = f.l.clase.obra(&f.l.titulo);
    if f.adulta {
        obra.clase = undaload_estampas::Clase::Adultos;
    }
    let tema = super::portadas::Tema {
        foto: foto_de(s, f.l.clase, f, limpia),
        ..super::portadas::Tema::de(obra, &f.l.titulo)
    };
    Some(super::portadas::portada(s, l, tema, medidas, l.tk.r_chip))
}

/// La imagen de una descarga que ya está entera: la misma que tiene en la Biblioteca. De lo de adultos, de lo que no se
/// puede abrir y de lo que no tiene, nada.
pub(in crate::vista) fn foto_de_descarga<'a>(s: &'a State, fila: &Fila) -> Foto<'a> {
    let suya = s.biblioteca.de_descarga(&fila.id);
    let Some(f) = suya.filter(|f| fila.terminada() && !f.adulta) else {
        return Foto::No;
    };
    if crate::continuar::es_adulta_la_fila(s, fila)
        || biblioteca::acceso(s, Some(fila), &f.e) != Acceso::Libre
    {
        return Foto::No;
    }
    foto_de(s, f.l.clase, f, true)
}

/// La imagen de una entrada, si la tiene. La que falta y se puede traer, se pide.
fn foto_de<'a>(s: &'a State, clase: Clase, f: &Ficha, limpia: bool) -> Foto<'a> {
    match clase {
        Clase::Musica if limpia => crate::musica::foto_de_caratula(s, &f.e.ruta),
        Clase::Musica => Foto::No,
        Clase::Peliculas | Clase::Series | Clase::Videos => {
            // La que tenga en su carpeta, antes que ninguna.
            if limpia && let suya @ Foto::Lista(..) = s.biblioteca.miniaturas.foto(f) {
                return suya;
            }
            let (clave, identidad) = crate::caratulas::de_la_ficha(f);
            let id = f.e.descarga.as_deref();
            // De lo de adultos no se pregunta a nadie.
            if limpia && !f.adulta {
                let sale = f.e.bajado || averiguar::sale_sola(s, f);
                let _ = s
                    .caratulas
                    .de_un_video(&clave, &identidad, &f.e.ruta, id, sale);
                if !s.caratulas.conocida(&clave) && s.estampas.espera() {
                    return Foto::Espera;
                }
            }
            s.caratulas.foto(&clave)
        }
        _ if limpia => s.biblioteca.miniaturas.foto(f),
        _ => Foto::No,
    }
}
