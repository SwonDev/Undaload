//! Descargas en columnas: una línea por descarga, con sus datos en su sitio. Se elige en «Ver como», y las cabeceras ordenan,
//! como en la Biblioteca.
//!
//! Cada fila es la misma que en la lista: se coge, se elige, se ordena en la cola y lleva el mismo menú. Aquí solo cambia lo
//! que se dibuja dentro.

use super::orden::a_cuanto_va;
use super::*;
use crate::descarga::Situacion;
use crate::lista::{self, Orden as Por};
use crate::menus::tabla;
use crate::state::Verificacion;

const ALTO: f32 = 44.0;
const DIBUJO: f32 = 24.0;
const AIRE: f32 = 12.0;
/// Lo menos que se le deja al nombre.
const NOMBRE: f32 = 200.0;
const ESTADO: f32 = 150.0;
const TAMANO: f32 = 74.0;
const VELOCIDAD: f32 = 92.0;
const FECHA: f32 = 96.0;

/// ¿Van en columnas? En estrecho no caben, y siguen en filas. Con la ficha al lado, sí: la fila pulsada no cambia de alto.
pub(super) fn puestas(s: &State, l: &Lienzo) -> bool {
    s.preferencias.lista_descargas.en_columnas && en_un_renglon(l)
}

/// Lo que mide una fila, para calcular la lista larga sin dibujarla.
pub(super) fn alto(l: &Lienzo) -> f32 {
    l.fila(ALTO)
}

/// Las que caben con el sitio que hay: el nombre, el estado y sus botones no se quitan.
struct Caben {
    estado: f32,
    tamano: bool,
    velocidad: bool,
    fecha: bool,
    botones: usize,
}

impl Caben {
    fn en(s: &State, l: &Lienzo) -> Self {
        let ancho = sitio(s, l).1;
        // Con la ficha al lado, lo que falta lo dice ella.
        let apretada = ancho < l.k.text_size(520.0);
        let estado = l.k.text_size(if apretada { 104.0 } else { ESTADO });
        let botones = if apretada { 1 } else { 3 };
        let fijo = ancho_de_que_es(DIBUJO) + estado + botones as f32 * ICONO + 3.0 * AIRE;
        let mut queda = ancho - fijo - l.k.text_size(NOMBRE);
        let mut cabe = |mide: f32| {
            let suyo = l.k.text_size(mide) + AIRE;
            let si = queda >= suyo;
            // Si no cabe una, las de detrás tampoco: se quitan siempre por el mismo lado.
            queda = if si { queda - suyo } else { 0.0 };
            si
        };
        Self {
            tamano: cabe(TAMANO),
            velocidad: cabe(VELOCIDAD),
            fecha: cabe(FECHA),
            estado,
            botones,
        }
    }
}

/// Los nombres de las columnas, que también las ordenan.
pub(super) fn cabeceras(s: &State, l: &Lienzo) -> El {
    let caben = Caben::en(s, l);
    let gustos = &s.preferencias.lista_descargas;
    let una = |por: Por, ancho: Option<f32>, al_final: bool| {
        let puesta = por == gustos.orden;
        let mut c = row().h_full().gap(4.0).items_center();
        c = match ancho {
            Some(w) => c.w(w),
            None => c.grow(1.0).min_w(0.0),
        };
        if al_final {
            c = c.justify_end();
        }
        c = c.child(
            text(por.nombre())
                .font(l.k.ty.text_small_medium)
                .color(l.tk.tinta[if puesta { 0 } else { 2 }])
                .truncate(),
        );
        // Por estado van en grupos, y eso no tiene más ni menos.
        if puesta && por != Por::Estado {
            // Hacia abajo, de más a menos.
            let vuelta = if gustos.al_reves { -1.0 } else { 1.0 };
            c = c.child(
                icon(&icons::DESPLEGAR, l.dibujo(11.0))
                    .color(l.tk.tinta[1])
                    .rotate(vuelta * std::f32::consts::FRAC_PI_2),
            );
        }
        c.key(format!("columna-de-descargas-{por:?}"))
            .role("button")
            .label(crate::idioma::dicho(tf!(
                "Ordenar por {}",
                formato::minuscula(por.nombre())
            )))
            .on_press(move |s: &mut State, tx: &mut Tx| lista::ordenar_por(s, por, tx))
    };
    let medida = |w: f32| Some(l.k.text_size(w));
    row()
        .key("cabeceras-descargas")
        .w_full()
        .h(l.k.text_size(28.0))
        .mt(12.0)
        .gap(AIRE)
        .items_center()
        .child(el().w(ancho_de_que_es(DIBUJO)))
        .child(una(Por::Nombre, None, false))
        .child(una(Por::Estado, Some(caben.estado), false))
        .children(caben.tamano.then(|| una(Por::Tamano, medida(TAMANO), true)))
        .children(
            caben
                .velocidad
                .then(|| una(Por::Velocidad, medida(VELOCIDAD), true)),
        )
        .children(caben.fecha.then(|| una(Por::Fecha, medida(FECHA), true)))
        .child(el().w(caben.botones as f32 * ICONO))
}

pub(super) fn fila(s: &State, l: &Lienzo, filas: &[Fila], parecidas: &Parecidas, f: &Fila) -> El {
    let caben = Caben::en(s, l);
    let opciones = descarga::opciones(s, f);
    let cual = cual(filas, parecidas, f);
    let ofrecida = descarga::ofrece(&opciones, Que::Mirar).is_some();
    let escogida = s.elegidas.tiene(&f.id);
    let suya = f.id.clone();
    let casilla = super::super::biblioteca::casilla_de(
        l,
        escogida,
        s.elegidas.hay(),
        true,
        move |s: &mut State, toque, tx: &mut Tx| elegidas::tocar_a_la_vista(s, &suya, toque, tx),
    );
    let cabeza = el()
        .shrink_by(0.0)
        .w(ancho_de_que_es(DIBUJO))
        .h(DIBUJO)
        .center();
    let cabeza = if s.elegidas.hay() {
        cabeza.child(casilla)
    } else {
        cabeza
            .child(que_es(s, l, f, DIBUJO))
            .child(casilla.absolute(-9.0, -6.0))
    };
    let nombre = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(titulo_pulsable(s, l, f, &cual, &opciones, ofrecida))
        .children(descarga::con_avance(s, f).then(|| barra(l, f)));
    let cifra = |que: String, ancho: f32| {
        row()
            .w(l.k.text_size(ancho))
            .justify_end()
            .child(dato(l, que).font_features([(*b"tnum", 1)]).truncate())
    };
    let velocidad = || match (a_cuanto_va(f), f.velocidad) {
        (Some(v), Some(baja)) if baja > 0 => formato::velocidad(v),
        (Some(v), _) => format!("↑ {}", formato::velocidad(v)),
        (None, _) => String::new(),
    };
    let fecha = || {
        let cuando = s.terminaron.get(&f.id).filter(|_| f.terminada());
        cuando.map_or_else(String::new, |c| formato::fecha(*c))
    };
    let dentro = row()
        .w_full()
        .min_h(alto(l) - 1.0)
        .gap(AIRE)
        .items_center()
        .child(cabeza)
        .child(nombre)
        .child(
            el().shrink_by(0.0)
                .w(caben.estado)
                .child(como_va(s, l, f, caben.estado).w_full()),
        )
        .children(
            caben
                .tamano
                .then(|| cifra(f.tamano.map_or_else(String::new, formato::tamano), TAMANO)),
        )
        .children(caben.velocidad.then(|| cifra(velocidad(), VELOCIDAD)))
        .children(caben.fecha.then(|| cifra(fecha(), FECHA)))
        .child(botones(s, l, f, &cual, &opciones, caben.botones));
    con_lo_suyo(s, l, f, &opciones, ofrecida, dentro)
}

/// Cómo va, en dos palabras. Un aviso se dice con las que caben, y todo, entero, al señalarlo.
fn como_va(s: &State, l: &Lienzo, f: &Fila, cabe: f32) -> El {
    let mut frases = descarga::frases(s, f, Hueco::Breve);
    if let Some(i) = frases.iter().position(es_aviso) {
        let mut aviso = frases.swap_remove(i);
        sin_mandar_reintentar(&mut aviso);
        acortar(l, &mut aviso, &descarga::en_pocas_palabras(s, f), cabe);
        return pintar(l, aviso, true);
    }
    let dichas: Vec<String> = frases
        .into_iter()
        .map(|x| crate::idioma::dicho(x.texto))
        .collect();
    let entero = dichas.join(" · ");
    let lleva = |que: &str| tf!("{que} · {:.0} %", f.progreso);
    let corto = match descarga::situacion(s, f) {
        Situacion::Bajando => match f.restante {
            Some(r) => tf!("{:.0} % · {}", f.progreso, formato::duracion(r)),
            None => tf!("{:.0} %", f.progreso),
        },
        Situacion::Comprobando => lleva(t!("Comprobando")),
        Situacion::EnCola(_) => t!("En cola").to_owned(),
        Situacion::EnPausa => lleva(t!("En pausa")),
        Situacion::Suya { .. } => t!("Es tuyo").to_owned(),
        Situacion::Terminada => match s.verificaciones.get(&f.id) {
            Some(Verificacion::Analizando) => t!("Analizando").to_owned(),
            _ => t!("Terminada").to_owned(),
        },
        _ => entero.clone(),
    };
    dato(l, corto)
        .font_features([(*b"tnum", 1)])
        .truncate()
        .help(entero)
}

/// Lo primero que se querría hacer con ella, su menú y quitarla. Con poco sitio, el menú, que lo lleva todo.
fn botones(
    s: &State,
    l: &Lienzo,
    f: &Fila,
    cual: &str,
    opciones: &[descarga::Opcion],
    caben: usize,
) -> El {
    let hace = |que: Que| {
        let id = f.id.clone();
        move |s: &mut State, tx: &mut Tx| entregar::hacer(s, &id, que, tx)
    };
    let clave = |que: Que| format!("{}-{}", que.clave(), f.id);
    let de = |que: Que| {
        let o = descarga::ofrece(opciones, que)?;
        let nombre = format!("{} {cual}", o.nombre.trim_end_matches('…'));
        let dibujo = tabla::icono_de(que.clave()).unwrap_or(&icons::ADELANTE);
        let pieza = boton(dibujo, &nombre).on_press(hace(que));
        Some(pieza.build(&l.k).key(clave(que)))
    };
    let marcha = || {
        let (nombre, orden) = descarga::marcha(s, f)?;
        let pieza = boton(icono_de_marcha(nombre, orden), &format!("{nombre} {cual}"));
        let pieza = pieza.on_press(hace(Que::Marcha));
        Some(pieza.build(&l.k).key(clave(Que::Marcha)))
    };
    let usa = || descarga::como_se_usa(s, f, opciones).and_then(de);
    let salida = descarga::salida(s, f).filter(|q| *q != Que::Marcha && *q != Que::Quitar);
    let primero = salida.and_then(de).or_else(|| {
        if f.terminada() {
            usa().or_else(marcha)
        } else {
            marcha().or_else(usa)
        }
    });
    let id = f.id.clone();
    let menu = boton(&icons::MAS_OPCIONES, &tf!("Más opciones de {cual}"))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            entregar::abrir_menu(s, &id, entregar::clave_menu(&id), tx);
        })
        .build(&l.k)
        .key(entregar::clave_menu(&f.id));
    let quitar = || {
        super::super::comprimidos::dejarlo(s, l, f, cual).unwrap_or_else(|| {
            boton(&icons::QUITAR, &tf!("Quitar {cual}"))
                .on_press(hace(Que::Quitar))
                .build(&l.k)
                .key(clave(Que::Quitar))
        })
    };
    // Al pausar o terminar cambian de una vez: a medio fundir, dos iconos se verían en el mismo sitio.
    let todos = s
        .recogida
        .de_una_vez(row().key(entregar::ACCIONES))
        .shrink_by(0.0)
        .w(caben as f32 * ICONO)
        .gap(2.0)
        .justify_end()
        .items_center();
    let todos = if caben > 1 {
        todos.children(primero).child(menu).child(quitar())
    } else {
        todos.child(menu)
    };
    let se_va = s.yendose.se_va(&f.id) || lista::sujeta_ya_quitada(s, &f.id);
    sin_verse(todos, se_va)
}
