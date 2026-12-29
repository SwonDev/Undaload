//! Explorar: los filtros, el muro de tarjetas y la ficha de un modelo.
//!
//! En la rejilla no hay botones: pulsar una tarjeta abre su ficha, y ahí está el único lleno. Sobre las
//! imágenes solo va la señal de que son un vídeo; lo demás se lee debajo, sobre el panel.

use std::borrow::Cow;

use crate::idioma::text;
use rune::{Color, El, GrowthSpec, Key, KeyEvent, LiveRegion, SurfaceFit, Tx, col, el, row};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Select, SelectAppearance,
    Skeleton, TextInput,
};
use undaload_engines::destinos::Destino;
use undaload_estampas::Obra;
use undaload_sources::SourceKind;
use undaload_sources::cuentas::Sitio;
use undaload_sources::explorar::{
    self as datos, Clase, Condiciones, Encaje, Muestra, Opcion, Orden, Pareja, Receta, Ruido,
    Tarjeta, Version,
};
use undaload_sources::red_privada::Via;

use super::ajustes::alternar_lista;
use super::bloques::{con_boton, superficie, titulado};
use super::buscar::abrir_web;
use super::marea::{Mar, la_que_cabe, olita};
use super::piezas::{
    Desliza, Diana as _, ancho_panel, barra_de_ficha, dato, estado, ficha as renglon,
    ficha_con_barra, grupo, linea, margen, mensaje, principal, sin_respuesta, tarda,
};
use super::portadas;
use super::vidrio::{HACIA_ABAJO, desplegar};
use super::vistazo::{Cifra, Galeria, abrir_en_grande};
use super::{Lienzo, Turno, por_turnos};
use crate::caratulas;
use crate::cuentas;
use crate::explorar::bajar::{self, Fase};
use crate::explorar::muro::{BANDA, Forma, Hacia, Puesta};
use crate::explorar::{self, Abierta, Contenido, previa};
use crate::formato;
use crate::icons;
use crate::menus::{self, Hoja, Linea, Sobre};
use crate::state::{Pantalla, State};

/// Lo más ancho que llega a ser el muro.
const TOPE: f32 = 1_320.0;
/// Radio de las tarjetas y sus imágenes.
const RADIO: f32 = 10.0;
/// Lo más alto que se ve un ejemplo en la ficha.
const EJEMPLO: f32 = 380.0;
/// Lo que mide una miniatura de la tira de ejemplos.
const MINIATURA: f32 = 56.0;
/// Y de alto la portada de uno que no tiene ejemplos.
const FRANJA: f32 = 96.0;

/// Lo que queda para el muro: el panel sin sus márgenes ni la ficha, si está abierta al lado.
pub(super) fn sitio(s: &State, l: &Lienzo) -> f32 {
    let ficha = if explorar::la_del_muro(s).is_some() && l.ancho >= super::resultados::DOS_COLUMNAS
    {
        s.ancho_detalle + 2.0
    } else {
        0.0
    };
    (ancho_panel(s, l) - ficha - 2.0 * margen(l)).min(TOPE)
}

/// Todo lo que va debajo del buscador.
pub(super) fn cuerpo(s: &State, l: &Lienzo) -> El {
    let ancho = sitio(s, l);
    let e = &s.explorar;
    let (cual, contenido) = if !e.tarjetas.is_empty() {
        ("con-modelos", muro(s, l, ancho))
    } else if e.trayendo || !e.empezado {
        ("esperando-modelos", esperando(s, l, ancho))
    } else {
        ("sin-modelos", nada(s, l))
    };
    col()
        .key("explorar")
        .w(ancho)
        .gap(14.0)
        .child(s.recogida.fija(filtros(s, l)))
        .children(falta_civitai(s, l).or_else(|| sabe_quien_eres(s, l)))
        .children(fallos(s, l))
        .child(por_turnos(
            el().key(cual).w_full().child(contenido),
            Turno::Releva,
            s.oceano.quieto.get(),
        ))
        .children((!e.tarjetas.is_empty()).then(|| pie(s, l)).flatten())
}

// ---------------------------------------------------------------------------------------------- filtros

/// Las que se ven siempre donde caben en la misma línea que el orden; las demás, en «Más».
const A_LA_VISTA: usize = 6;

fn clases(s: &State, l: &Lienzo, en_una: bool) -> El {
    let puesta = s.explorar.filtros.clase;
    let tira = row()
        .key("clases")
        .role("group")
        .label(t!("Clase de modelo"))
        .min_w(0.0)
        .gap(4.0)
        .items_center();
    if !en_una {
        return tira
            .w_full()
            .deslizar_de_lado()
            .children(Clase::TODAS.map(|clase| ficha_de_clase(l, clase, clase == puesta)));
    }
    let (delante, detras) = Clase::TODAS.split_at(A_LA_VISTA);
    // La elegida se ve siempre, aunque sea de las de dentro.
    let de_dentro = detras.iter().copied().find(|c| *c == puesta);
    let detras: Vec<Clase> = detras.to_vec();
    const ANCLA: &str = "mas-clases";
    let mas = Button::new(t!("Más"))
        .trailing_with(punta_de_lista())
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            let lineas = detras.iter().enumerate().map(|(i, c)| {
                Linea::nueva(format!("clase:{i}"), c.nombre())
                    .marcada(*c == s.explorar.filtros.clase)
            });
            let hoja = Hoja::de(lineas.collect());
            let detras = detras.clone();
            menus::abrir_hoja(s, hoja, ANCLA, tx, move |s: &mut State, elegida, _| {
                let i = elegida.strip_prefix("clase:").and_then(|i| i.parse().ok());
                if let Some(clase) = i.and_then(|i: usize| detras.get(i)) {
                    explorar::elegir_clase(s, *clase);
                }
            });
        })
        .build(&l.k)
        .label(t!("Más clases de modelo"))
        .key(ANCLA);
    tira.children(
        delante
            .iter()
            .copied()
            .chain(de_dentro)
            .map(|clase| ficha_de_clase(l, clase, clase == puesta)),
    )
    .child(mas)
}

/// La punta de un botón que abre una lista.
fn punta_de_lista() -> impl FnMut(Color) -> El {
    |tinta| rune::icon(&icons::PUNTA_ABAJO, 14.0).color(tinta)
}

fn ficha_de_clase(l: &Lienzo, clase: Clase, elegida: bool) -> El {
    let ficha = el()
        .key(format!("clase-{}", clase.nombre()))
        .role("button")
        .label(crate::idioma::dicho(tf!("Ver {}", clase.nombre())))
        .checked(elegida)
        .h(l.k.text_size(28.0))
        .px(10.0)
        .center()
        .radius(l.tk.r_chip)
        .press_scale(0.97)
        .help(crate::idioma::dicho(clase.que_hace()))
        .on_press(move |s: &mut State| explorar::elegir_clase(s, clase))
        .child(text(clase.nombre()).font(l.k.ty.ui).color(if elegida {
            l.tk.tinta[0]
        } else {
            l.tk.tinta[1]
        }));
    if elegida {
        ficha.fill(l.tk.fill[2])
    } else {
        ficha.hover_fill(l.tk.fill[1])
    }
}

/// «Destacados ⌄»: qué se ve primero.
fn orden(s: &State, l: &Lienzo) -> El {
    const ANCLA: &str = "orden-de-explorar";
    let puesto = Orden::TODOS
        .iter()
        .position(|o| *o == s.explorar.filtros.orden)
        .unwrap_or(0);
    let nombre = undaload_idioma::texto(Orden::NOMBRES[puesto]);
    Button::new(crate::idioma::dicho(nombre))
        .trailing_with(punta_de_lista())
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            let lineas = Orden::NOMBRES.iter().enumerate().map(|(i, n)| {
                Linea::nueva(format!("orden:{i}"), undaload_idioma::texto(n)).marcada(i == puesto)
            });
            let hoja = Hoja::de(lineas.collect());
            menus::abrir_hoja(s, hoja, ANCLA, tx, |s: &mut State, elegido, _| {
                let i = elegido.strip_prefix("orden:").and_then(|i| i.parse().ok());
                if let Some(orden) = i.and_then(|i: usize| Orden::TODOS.get(i)) {
                    explorar::filtrar(s, |f| f.orden = *orden);
                }
            });
        })
        .build(&l.k)
        .label(crate::idioma::dicho(tf!("Qué se ve primero: {nombre}")))
        .key(ANCLA)
}

/// El embudo: enseña los demás filtros. Con alguno puesto va lleno, que si no, no se sabría por qué faltan modelos.
fn embudo(s: &State, l: &Lienzo) -> El {
    let (abierto, puestos) = (s.explorar.filtrando, explorar::con_filtros(s));
    let dicho = match (abierto, puestos) {
        (true, _) => t!("Ocultar los filtros"),
        (false, true) => t!("Ver los filtros. Hay alguno puesto"),
        (false, false) => t!("Ver los filtros"),
    };
    let boton = el()
        .key("embudo-de-explorar")
        .role("button")
        .label(dicho)
        .help(dicho)
        .expanded(abierto)
        .w(l.k.text_size(28.0))
        .h(l.k.text_size(28.0))
        .center()
        .radius(l.tk.r_ctl)
        .press_scale(0.97)
        .on_press(|s: &mut State| s.explorar.filtrando = !s.explorar.filtrando)
        .child(rune::icon(&icons::EMBUDO, 16.0).color(if puestos {
            l.tk.accent
        } else {
            l.tk.tinta[1]
        }));
    if abierto || puestos {
        boton.fill(l.tk.fill[2])
    } else {
        boton.hover_fill(l.tk.fill[1])
    }
}

textos! { const CUALQUIERA: &str = t!("Todas las familias"); }

fn familias(s: &State) -> Option<Select> {
    let clase = s.explorar.filtros.clase;
    let mut nombres = vec![(*CUALQUIERA).to_owned()];
    nombres.extend(datos::familias(clase).map(|f| f.nombre.to_owned()));
    if nombres.len() == 1 {
        return None;
    }
    let puesta = nombres
        .iter()
        .position(|n| n == s.explorar.filtros.familia.unwrap_or(*CUALQUIERA))
        .unwrap_or(0);
    Some(
        Select::new("explorar-familia", &nombres)
            .label(t!("Familia"))
            .appearance(SelectAppearance::Field)
            .width(172.0)
            .current(Some(s.explorar.filtros.familia.unwrap_or(*CUALQUIERA)))
            .open(s.selectores.abierto == Some("explorar-familia"))
            .on_toggle_tx(move |s: &mut State, tx: &mut Tx| {
                alternar_lista(s, tx, "explorar-familia", puesta)
            })
            .on_close(|s: &mut State| s.selectores.abierto = None)
            .on_choose(|s: &mut State, valor: &str, _| {
                s.selectores.abierto = None;
                let clase = s.explorar.filtros.clase;
                let familia = datos::familias(clase)
                    .find(|f| f.nombre == valor)
                    .map(|f| f.nombre);
                explorar::filtrar(s, |f| f.familia = familia);
            }),
    )
}

fn filtros(s: &State, l: &Lienzo) -> El {
    let f = &s.explorar.filtros;
    let cabe = explorar::equipo(s).map(|equipo| {
        let puesto = f.cabe.is_some();
        let boton = row()
            .key("cabe-en-tu-mac")
            .role("button")
            .label(t!("Solo lo que cabe en tu Mac"))
            .checked(puesto)
            .h(l.k.text_size(28.0))
            .px(10.0)
            .gap(6.0)
            .items_center()
            .radius(l.tk.r_ctl)
            .press_scale(0.97)
            .help(crate::idioma::dicho(tf!(
                "Es una cuenta con los {:.0} GB de memoria de tu Mac y lo que ocupa cada modelo",
                equipo.memoria_gib
            )))
            .on_press(explorar::alternar_cabe)
            .children(puesto.then(|| rune::icon(&icons::HECHO, 14.0).color(l.tk.accent)))
            .child(
                text(t!("Cabe en tu Mac"))
                    .key("cabe-en-tu-mac-dicho")
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[if puesto { 0 } else { 1 }]),
            );
        if puesto {
            boton.fill(l.tk.fill[2]).border(1.0, l.tk.line[2])
        } else {
            boton.fill(l.tk.fill[0]).hover_fill(l.tk.fill[1])
        }
    });
    let palabras = row()
        .w(if l.compacto { 168.0 } else { 190.0 })
        .h(l.k.text_size(28.0))
        .px(10.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .fill(l.tk.relleno_campo())
        .border(1.0, l.tk.line[2])
        .child(
            TextInput::new(&s.explorar.palabras)
                .plain()
                .label(t!("Filtrar por palabras"))
                .placeholder(super::piezas::ayuda(t!("Filtrar por palabras")))
                .width(None)
                .on_edit(|s: &mut State| &mut s.explorar.palabras)
                .on_submit(|s: &mut State, _: &mut Tx| explorar::por_palabras(s))
                .build(&l.k)
                .key("explorar-palabras")
                .grow(1.0)
                .min_w(0.0),
        );
    let quitar = explorar::con_filtros(s).then(|| {
        Button::new(t!("Quitar filtros"))
            .variant(ButtonVariant::Ghost)
            .on_press(explorar::quitar_filtros)
            .build(&l.k)
            .key("quitar-filtros")
    });
    let en_una = en_una_linea(s, l);
    let mandos = [orden(s, l), embudo(s, l)];
    let mut pila = col().key("filtros-de-explorar").w_full().gap(10.0);
    pila = if en_una {
        pila.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(clases(s, l, true))
                .child(el().grow(1.0))
                .children(mandos),
        )
    } else {
        pila.child(clases(s, l, false)).child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .children(mandos),
        )
    };
    // En estrecho, una sola línea que se desliza.
    let demas = s.explorar.filtrando.then(|| {
        row()
            .key("mas-filtros")
            .w_full()
            .gap(8.0)
            .items_center()
            .children(cabe)
            .children(familias(s).map(|f| f.build_trigger(&l.k)))
            .child(palabras)
            .children(quitar)
            .deslizar_de_lado()
    });
    pila.children(demas).children(solo_de_alguien(s, l))
}

/// Se mira solo lo de alguien: de quién, y cómo dejar de hacerlo.
fn solo_de_alguien(s: &State, l: &Lienzo) -> Option<El> {
    let (sitio, autor) = s.explorar.filtros.autor.as_ref()?;
    let ayuda = tf!("Ver también lo de los demás, y no solo lo de {autor}");
    Some(
        row().key("solo-de-alguien").w_full().child(
            row()
                .key("quitar-autor")
                .diana()
                .role("button")
                .label(crate::idioma::dicho(ayuda.clone()))
                .help(crate::idioma::dicho(ayuda))
                .h(l.k.text_size(24.0))
                .px(8.0)
                .gap(6.0)
                .items_center()
                .radius(l.tk.r_chip)
                .fill(l.tk.fill[1])
                .hover_fill(l.tk.fill[2])
                .press_scale(0.97)
                .on_press(explorar::quitar_autor)
                .child(
                    text(tf!("Solo de {autor}, en {}", sitio.nombre()))
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[0])
                        .max_w(l.k.text_size(260.0))
                        .truncate(),
                )
                .child(rune::icon(&icons::QUITAR, 12.0).color(l.tk.tinta[1])),
        ),
    )
}

/// ¿Caben las clases, el orden y el embudo en la misma línea?
fn en_una_linea(s: &State, l: &Lienzo) -> bool {
    /// Con la clase más larga de las de dentro puesta.
    const HACE_FALTA: f32 = 700.0;
    sitio(s, l) >= l.k.text_size(HACE_FALTA)
}

/// Las listas de los desplegables, por encima de todo.
pub(super) fn capas(s: &State, l: &Lienzo, capas: &mut Vec<El>) {
    if s.pantalla != Pantalla::Buscar || !super::en_explorar(s) {
        return;
    }
    let todos = [familias(s), versiones(s), destinos(s)];
    for select in todos.into_iter().flatten() {
        desplegar(l, capas, HACIA_ABAJO, |k, capas| {
            select.build_overlay(k, capas);
        });
    }
}

// --------------------------------------------------------------------------------------- lo que se dice

/// Por qué no sale nada de Civitai, y cómo arreglarlo.
fn falta_civitai(s: &State, l: &Lienzo) -> Option<El> {
    explorar::falta_civitai(s).then(|| conecta_civitai(l))
}

/// Con la búsqueda privada y su cuenta puesta: por dónde se le pregunta ahora, y qué sabe de ella.
fn por_donde_se_le_pregunta(s: &State) -> &'static str {
    match s.via {
        Via::Tor => t!("A Civitai se le pregunta por Tor, pero con tu cuenta: sabe que eres tú."),
        Via::Esperando => t!("Tor no responde: a Civitai se le preguntará cuando vuelva."),
        Via::Avisando | Via::Normal => t!(
            "Tor no responde: a Civitai se le pregunta por tu conexión normal y con tu cuenta. Sabe que eres tú y ve tu dirección."
        ),
    }
}

fn se_le_pregunta(s: &State, l: &Lienzo) -> El {
    dato(l, por_donde_se_le_pregunta(s))
        .max_lines(0)
        .key("civitai-en-privado")
}

/// Con la búsqueda privada, que Civitai sabe de quién es la cuenta.
fn sabe_quien_eres(s: &State, l: &Lienzo) -> Option<El> {
    let se_dice = s.preferencias.privada
        && cuentas::lista(s, Sitio::Civitai)
        && explorar::es_de_civitai(&s.explorar.filtros);
    se_dice.then(|| se_le_pregunta(s, l))
}

/// «Conecta tu cuenta de Civitai», con su botón. La misma línea en Explorar y al buscar modelos.
fn conecta_civitai(l: &Lienzo) -> El {
    row()
        .key("conecta-civitai")
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .fill(l.tk.fill[0])
        .border(1.0, l.tk.line[0])
        .child(
            text(formato::juntas(t!(
                "Conecta tu cuenta de Civitai para ver también sus modelos. Es gratis y así lo piden sus condiciones."
            )))
            .font(l.k.ty.ui)
            .color(l.tk.tinta[1])
            .wrap()
            .min_w(0.0)
            .grow(1.0),
        )
        .child(
            Button::new(t!("Conectar"))
                .on_press(|s: &mut State, tx: &mut Tx| cuentas::conectar(s, Sitio::Civitai, tx))
                .build(&l.k)
                .label(t!("Conectar tu cuenta de Civitai"))
                .key("conectar-civitai"),
        )
}

/// Lo mismo al buscar modelos con palabras.
pub(super) fn falta_al_buscar(s: &State, l: &Lienzo) -> Option<El> {
    if s.categoria != Some(undaload_sources::Category::Modelos) {
        return None;
    }
    if !cuentas::lista(s, Sitio::Civitai) {
        return Some(conecta_civitai(l));
    }
    s.preferencias.privada.then(|| se_le_pregunta(s, l))
}

/// Lo que no ha contestado. Lo que sí, se sigue viendo.
fn fallos(s: &State, l: &Lienzo) -> Option<El> {
    let fallos = explorar::fallos(&s.explorar);
    if fallos.is_empty() || s.explorar.tarjetas.is_empty() {
        return None;
    }
    let dicho: Vec<String> = fallos
        .iter()
        .map(|(sitio, motivo)| format!("{}: {}", sitio.nombre(), formato::minuscula(motivo)))
        .collect();
    Some(
        row()
            .key("fallos-de-explorar")
            .w_full()
            .gap(12.0)
            .items_center()
            .flex_wrap()
            .child(
                estado(l, &icons::ALERTA, dicho.join(" · "), l.tk.warn)
                    .live_region(LiveRegion::Polite),
            )
            .child(repetir(l)),
    )
}

fn repetir(l: &Lienzo) -> El {
    Button::new(t!("Volver a intentarlo"))
        .on_press(explorar::repetir)
        .build(&l.k)
        .key("repetir-explorar")
}

/// Lo que mide el mensaje de que no hay ninguno, si cabe.
const SIN_NADA: f32 = 320.0;

/// Lo que ocupa lo que va encima de ese mensaje.
fn lo_de_encima(s: &State, l: &Lienzo) -> f32 {
    /// El buscador con sus categorías, una línea de filtros y el aire de entre ellos.
    const LO_DE_ARRIBA: f32 = 226.0;
    /// Cada línea más de filtros.
    const OTRA: f32 = 38.0;
    let lineas = u8::from(!en_una_linea(s, l)) + u8::from(s.explorar.filtrando);
    l.k.text_size(LO_DE_ARRIBA + OTRA * f32::from(lineas))
}

/// En una ventana baja se queda en lo que haya, para que su botón no caiga por debajo del borde: es la ola la que se encoge.
fn alto_del_mensaje(s: &State, l: &Lienzo) -> f32 {
    /// El marco y el aire del pie de la hoja.
    const AL_PIE: f32 = 52.0;
    let dicho = l.sin_nada.map_or(0.0, |[_, dicho]| dicho).min(SIN_NADA);
    (l.alto - l.flota - lo_de_encima(s, l) - AL_PIE).clamp(dicho, SIN_NADA)
}

/// El agua que cabe debajo de ese mensaje. Con modelos a la vista, o por llegar, ninguna.
pub(super) fn orilla(s: &State, l: &Lienzo) -> Mar {
    let e = &s.explorar;
    if !e.tarjetas.is_empty() || e.trayendo || !e.empezado || e.ficha.is_some() {
        return Mar::Bajamar;
    }
    let cabe = la_que_cabe(l.alto - l.flota - lo_de_encima(s, l) - SIN_NADA);
    if explorar::fallos(e).is_empty() {
        cabe
    } else {
        cabe.en_bajamar()
    }
}

fn nada(s: &State, l: &Lienzo) -> El {
    let e = &s.explorar;
    // Va debajo de los filtros: sin el hueco que deja abajo en las pantallas enteras.
    let alto = alto_del_mensaje(s, l);
    let caja = |m: El| el().w_full().h(alto).child(m.pb(0.0));
    let fallos = explorar::fallos(e);
    if let Some((_, motivo)) = fallos.first() {
        let quienes: Vec<&str> = fallos.iter().map(|(sitio, _)| sitio.nombre()).collect();
        let titulo = tf!(
            "{} no {}",
            quienes.join(t!(" y ")),
            if quienes.len() == 1 {
                t!("contesta")
            } else {
                t!("contestan")
            }
        );
        return caja(sin_respuesta(
            s,
            l,
            &titulo,
            &tf!("{motivo}. Lo que ya tienes sigue en Descargas."),
            Some(repetir(l)),
        ));
    }
    let clase = e.filtros.clase;
    if explorar::con_filtros(s) {
        let explica = if e.filtros.cabe.is_some() {
            t!("Puede que los haya, pero que pidan más memoria de la que tiene tu Mac.")
        } else {
            t!("Prueba con otras palabras o con otra familia.")
        };
        return caja(mensaje(
            s,
            l,
            t!("Nada con estos filtros"),
            explica,
            Some(
                Button::new(t!("Ver todos"))
                    .on_press(explorar::quitar_filtros)
                    .build(&l.k)
                    .label(t!("Ver todos, sin filtros"))
                    .key("quitar-filtros-vacio"),
            ),
        ));
    }
    caja(mensaje(
        s,
        l,
        &tf!("Ahora mismo no hay nada en {}", clase.nombre()),
        if clase == Clase::Adultos && cuentas::lista(s, Sitio::Civitai) {
            t!(
                "Civitai enseña lo que deja ver tu cuenta. Mira en otra clase, o vuelve dentro de un rato."
            )
        } else {
            t!("Mira en otra clase, o vuelve dentro de un rato.")
        },
        Some(repetir(l)),
    ))
}

/// Huecos con la forma que tendrá el muro.
fn esperando(s: &State, l: &Lienzo, ancho: f32) -> El {
    let (columnas, cada) = explorar::muro::columnas(ancho);
    const ALTOS: [f32; 6] = [1.3, 0.8, 1.0, 1.4, 0.7, 1.1];
    let huecos = row()
        .key("explorar-esperando")
        .role("status")
        .label(t!("Preguntando qué modelos hay"))
        .w_full()
        .gap(explorar::muro::HUECO)
        .items_start()
        .children((0..columnas).map(|c| {
            col()
                .w(cada)
                .gap(explorar::muro::HUECO)
                .children((0..2).map(|f| {
                    col()
                        .w_full()
                        .gap(8.0)
                        .child(
                            Skeleton::new()
                                .width(cada)
                                .height((cada * ALTOS[(c + f * 2) % ALTOS.len()]).round())
                                .build(&l.k),
                        )
                        .child(Skeleton::new().width(cada * 0.7).height(12.0).build(&l.k))
                        .child(Skeleton::new().width(cada * 0.45).height(9.0).build(&l.k))
                }))
        }));
    el().w_full()
        .child(huecos)
        .child(tarda(s, l, t!("Preguntando qué modelos hay")))
}

fn pie(s: &State, l: &Lienzo) -> Option<El> {
    let e = &s.explorar;
    let dicho = if e.trayendo {
        return Some(
            row()
                .key("explorar-trayendo")
                .w_full()
                .h(l.k.text_size(36.0))
                .gap(8.0)
                .center()
                .child(olita(l))
                .child(dato(l, t!("Trayendo más"))),
        );
    } else if explorar::hay_mas(e) {
        return None;
    } else {
        tf!(
            "Eso es todo: {} modelos",
            formato::cantidad(e.tarjetas.len() as u64)
        )
    };
    Some(
        row()
            .key("explorar-fin")
            .w_full()
            .h(l.k.text_size(36.0))
            .center()
            .child(dato(l, dicho)),
    )
}

// ------------------------------------------------------------------------------------------------- muro

fn forma(t: &Tarjeta) -> Forma {
    match t.muestras.first() {
        // La que no dice su proporción se enseña cuadrada.
        Some(m) => Forma::Imagen(m.proporcion.unwrap_or(1.0)),
        None => Forma::Portada,
    }
}

fn clave_de_tarjeta(i: usize) -> String {
    format!("modelo-{i}")
}

fn muro(s: &State, l: &Lienzo, ancho: f32) -> El {
    let e = &s.explorar;
    let (bandas, version) = {
        let mut muro = e.muro.borrow_mut();
        let rehacer = e.muro_de.replace(e.vuelta()) != e.vuelta();
        let escala = l.k.text_size(100.0) / 100.0;
        muro.poner(e.tarjetas.len(), ancho, escala, rehacer, |i| {
            forma(&e.tarjetas[i])
        });
        (muro.bandas(), muro.version)
    };
    let lienzo = l.clone();
    col()
        .key("muro")
        .role("list")
        .label(t!("Modelos"))
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            bandas,
            BANDA,
            |_: &State, b| Cow::Owned(format!("banda-{b}")),
            move |s: &State, b| banda(s, &lienzo, b),
        )
        .virtual_row_heights(|s: &State, b| s.explorar.muro.borrow().alto_de(b))
        .virtual_row_heights_version(version)
        .virtual_overscan(0.5, 0.25)
        .on_visible_rows(explorar::al_ver)
        .focus_group()
        .focus_group_memory(true)
        // Las flechas van a la de al lado como se ve, y no a la siguiente en la lista.
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let hacia = match ev.key {
                Key::Left => Hacia::Izquierda,
                Key::Right => Hacia::Derecha,
                Key::Up => Hacia::Arriba,
                Key::Down => Hacia::Abajo,
                _ => return false,
            };
            if explorar::mover(s, hacia).is_none() {
                return false;
            }
            if let Some(i) = s.explorar.activa {
                let clave = clave_de_tarjeta(i);
                tx.scroll_into_view_in("explorar-hoja", clave.clone());
                tx.focus(clave, true);
            }
            true
        })
}

fn banda(s: &State, l: &Lienzo, b: usize) -> El {
    let e = &s.explorar;
    let muro = e.muro.borrow();
    let ancho = muro.ancho;
    el().w_full().h(muro.alto_de(b)).children(
        muro.en_banda(b)
            .filter_map(|(i, p)| Some(tarjeta(s, l, i, e.tarjetas.get(i)?, p, ancho)))
            .collect::<Vec<_>>(),
    )
}

/// Si cabe y lo que ocupa, dicho: en estrecho se corta lo segundo.
fn si_cabe(s: &State, t: &Tarjeta) -> String {
    let encaje = explorar::equipo(s).map_or(Encaje::NoSeSabe, |e| t.encaje(e));
    let ocupa = t.ocupa.map(|b| {
        let ocupa = formato::tamano(b);
        if t.a_ojo { tf!("unos {ocupa}") } else { ocupa }
    });
    match (ocupa, palabra_de(encaje)) {
        (Some(o), "") => o,
        (Some(o), p) => format!("{p} · {o}"),
        (None, _) => t!("tamaño en su ficha").to_owned(),
    }
}

fn cabe(s: &State, l: &Lienzo, t: &Tarjeta) -> El {
    let encaje = explorar::equipo(s).map_or(Encaje::NoSeSabe, |e| t.encaje(e));
    let (icono, color) = de_encaje(l, encaje);
    row()
        .w_full()
        .gap(5.0)
        .items_center()
        .children(icono.map(|i| rune::icon(i, 13.0).color(color)))
        .child(dato(l, si_cabe(s, t)).min_w(0.0).grow(1.0))
}

fn palabra_de(e: Encaje) -> &'static str {
    match e {
        Encaje::Bien => t!("cabe"),
        Encaje::Justo => t!("justo"),
        Encaje::No => t!("no cabe"),
        Encaje::ConSuBase | Encaje::NoSeSabe => "",
    }
}

fn de_encaje(l: &Lienzo, e: Encaje) -> (Option<&'static rune::Icon>, Color) {
    match e {
        Encaje::Bien => (Some(&icons::HECHO), l.tk.ok),
        Encaje::Justo => (Some(&icons::ALERTA), l.tk.warn),
        Encaje::No => (Some(&icons::QUITAR), l.tk.bad),
        Encaje::ConSuBase | Encaje::NoSeSabe => (None, l.tk.tinta[2]),
    }
}

/// ¿Se están viendo varias clases a la vez?
fn mezcla(s: &State) -> bool {
    matches!(s.explorar.filtros.clase, Clase::Todo | Clase::Adultos)
}

/// Que es para adultos, donde va mezclado con lo demás.
fn para_adultos(s: &State, t: &Tarjeta) -> Option<String> {
    let mezclado = s.explorar.filtros.clase != Clase::Adultos;
    (t.adultos && mezclado).then(|| t!("Para adultos").to_owned())
}

/// De qué va, en tres palabras: la clase si se está mirando de todo, y su base si no.
fn de_que_va(s: &State, t: &Tarjeta) -> String {
    let mezclado = mezcla(s);
    let mut partes: Vec<String> = para_adultos(s, t).into_iter().collect();
    if mezclado {
        partes.push(t.clase.nombre().to_owned());
    }
    partes.extend(
        t.base
            .clone()
            .filter(|_| !mezclado || t.clase.es_complemento()),
    );
    partes.push(t.autor.clone());
    partes.join(" · ")
}

fn tarjeta(s: &State, l: &Lienzo, i: usize, t: &Tarjeta, p: Puesta, ancho: f32) -> El {
    let abierta = s
        .explorar
        .ficha
        .as_ref()
        .is_some_and(|a| a.tarjeta.clave() == t.clave());
    let de_que = de_que_va(s, t);
    let marca = para_adultos(s, t).into_iter();
    let de_su_autor = marca
        .chain([t.autor.clone()])
        .collect::<Vec<_>>()
        .join(" · ");
    // Lo mismo que se lee, en el mismo orden.
    let suyo = de_su_autor.clone();
    let dicho = match t.muestras.first() {
        Some(_) => format!("{}, {de_que}, {}", t.nombre, si_cabe(s, t)),
        None => {
            let arriba = arriba(s, t).into_iter().flatten();
            let mut partes: Vec<String> = arriba.collect();
            partes.extend([t.nombre.clone(), de_su_autor, si_cabe(s, t)]);
            partes.join(", ")
        }
    };
    let base = col()
        .key(clave_de_tarjeta(i))
        .absolute(p.x, p.y)
        .w(ancho)
        .h(p.alto)
        .role("button")
        .label(crate::idioma::dicho(dicho))
        .a11y_selected(abierta)
        .radius(RADIO)
        .press_scale(0.985)
        .on_hover_change(move |s: &mut State, dentro, _: &mut Tx| {
            if dentro {
                s.explorar.encima = Some(i);
            } else if s.explorar.encima == Some(i) {
                s.explorar.encima = None;
            }
        })
        .on_press(move |s: &mut State| explorar::abrir_ficha(s, i))
        .on_secondary_press(menus::al_pulsar(Sobre::Modelo(t.clave())));
    let marcada = |que: El| {
        if abierta {
            que.border(2.0, l.tk.accent)
        } else {
            que
        }
    };
    let medidas = [ancho, p.imagen];
    let Some(muestra) = t.muestras.first() else {
        return base
            .gap(7.0)
            .child(marcada(con_nombre(s, l, t, medidas)))
            .child(
                col()
                    .w_full()
                    .px(2.0)
                    .gap(1.0)
                    .child(dato(l, suyo))
                    .child(cabe(s, l, t)),
            );
    };
    let mut imagen = en_puntos(s, l, t, muestra, medidas);
    if let Some(video) = &muestra.video {
        imagen = match previa::superficie(s, video) {
            Some(cuadro) => imagen.child(se_mueve(cuadro, ancho, p.imagen)),
            None => imagen.child(senal_de_video(l).absolute(8.0, p.imagen - 30.0)),
        };
    }
    base.gap(7.0).child(marcada(imagen)).child(
        col()
            .w_full()
            .px(2.0)
            .gap(1.0)
            .child(
                text(t.nombre.clone())
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[0])
                    .truncate()
                    .help_when_truncated(t.nombre.clone()),
            )
            .child(dato(l, de_que))
            .child(cabe(s, l, t)),
    )
}

/// El ejemplo de un modelo, pasado a puntos; al señalarlo se ve el de verdad. Los de adultos, en su sección, tal
/// como son.
fn en_puntos(s: &State, l: &Lienzo, t: &Tarjeta, m: &Muestra, medidas: [f32; 2]) -> El {
    if t.adultos {
        return foto(s, l, t, m, medidas, RADIO, true);
    }
    let tema = portadas::Tema {
        foto: crate::caratulas::foto_de_fuera(s, &m.mini),
        familia: familia(s, t),
        ..portadas::Tema::de(de_que_es(t), &t.id)
    };
    portadas::portada(s, l, tema, medidas, RADIO)
}

/// El ejemplo de un modelo, recortado a su sitio. Mientras llega, o si no se puede traer, una portada nuestra.
fn foto(
    s: &State,
    l: &Lienzo,
    t: &Tarjeta,
    m: &Muestra,
    [ancho, alto]: [f32; 2],
    radio: f32,
    se_ensena: bool,
) -> El {
    foto_en(
        s,
        l,
        t,
        m,
        [ancho, alto],
        radio,
        se_ensena,
        SurfaceFit::Fill,
    )
}

/// La misma, entera o llenando su sitio.
#[allow(clippy::too_many_arguments)]
fn foto_en(
    s: &State,
    l: &Lienzo,
    t: &Tarjeta,
    m: &Muestra,
    [ancho, alto]: [f32; 2],
    radio: f32,
    se_ensena: bool,
    como: SurfaceFit,
) -> El {
    let suya = se_ensena
        .then(|| {
            s.caratulas
                .ejemplo(SourceKind::Civitai, &m.mini, false, t.adultos || m.adulta)
        })
        .flatten();
    match suya {
        Some(imagen) => el()
            .w(ancho)
            .h(alto)
            .radius(radio)
            .a11y_hidden()
            .inert()
            .fill(l.tk.bg[1])
            .children(
                matches!(como, SurfaceFit::Fit)
                    .then(|| s.caratulas.orillas(&m.mini, false))
                    .flatten()
                    .map(|o| portadas::lados(l, &o, alto, radio)),
            )
            .child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .radius(radio)
                    .pixels_fit(imagen.pixels(), como),
            ),
        None => portada(s, l, t, [ancho, alto], radio),
    }
}

/// La portada de un modelo sin imagen, sin nada escrito: su nombre va al lado.
fn portada(s: &State, l: &Lienzo, t: &Tarjeta, medidas: [f32; 2], radio: f32) -> El {
    let tema = portadas::Tema {
        familia: familia(s, t),
        ..portadas::Tema::de(de_que_es(t), &t.id)
    };
    portadas::portada(s, l, tema, medidas, radio)
}

/// La de una tarjeta sin imagen: su nombre, grande, y en las esquinas qué hace y cómo de grande es.
fn con_nombre(s: &State, l: &Lienzo, t: &Tarjeta, medidas: [f32; 2]) -> El {
    let nombre = formato::partible(&t.nombre);
    let arriba = arriba(s, t).map(Option::unwrap_or_default);
    let tema = portadas::Tema {
        familia: familia(s, t),
        arriba: Some([&arriba[0], &arriba[1]]),
        titulo: Some(&nombre),
        ..portadas::Tema::de(de_que_es(t), &t.id)
    };
    portadas::portada(s, l, tema, medidas, RADIO)
}

/// Al mirar de todo, cada clase lleva siempre las mismas aguas: el muro se lee por colores.
fn familia(s: &State, t: &Tarjeta) -> Option<usize> {
    mezcla(s)
        .then(|| Clase::TODAS.iter().position(|c| *c == t.clase))
        .flatten()
}

/// De qué va su portada: lo que diga su nombre y, si no dice nada, lo que sabe hacer.
fn de_que_es(t: &Tarjeta) -> Obra<'_> {
    let sabe = match t.clase {
        Clase::Chat if habla_de_codigo(&t.nombre) => "m_codigo",
        Clase::Chat => "m_chat",
        Clase::Imagen => "m_imagen",
        Clase::Video => "m_video",
        Clase::Transcribir => "m_transcribir",
        Clase::Voz => "m_voz",
        Clase::Musica => "m_musica",
        Clase::TresD => "m_3d",
        Clase::Lora => "m_lora",
        Clase::ControlNet => "m_controlnet",
        Clase::Vae => "m_vae",
        Clase::Ampliar => "m_ampliar",
        Clase::Todo | Clase::Adultos => "",
    };
    let categoria = if t.adultos {
        undaload_sources::Category::Adult
    } else {
        undaload_sources::Category::Modelos
    };
    Obra {
        genero: Some(sabe),
        ..crate::estampas::obra(categoria, &t.nombre)
    }
}

fn habla_de_codigo(nombre: &str) -> bool {
    nombre.split(|c: char| !c.is_alphanumeric()).any(|p| {
        ["code", "coder", "coding"]
            .iter()
            .any(|c| p.eq_ignore_ascii_case(c))
    })
}

/// El vídeo en marcha, justo encima de su imagen.
fn se_mueve(cuadro: &rune::NativeSurface, ancho: f32, alto: f32) -> El {
    el().absolute(0.0, 0.0)
        .w(ancho)
        .h(alto)
        .radius(RADIO)
        .native_surface(cuadro, SurfaceFit::Fill)
        .a11y_hidden()
        .inert()
}

/// Que se mueve: blanco sobre negro, que se lee con cualquier imagen debajo.
fn senal_de_video(_: &Lienzo) -> El {
    el().w(22.0)
        .h(22.0)
        .radius(11.0)
        .fill(Color::srgb_u8(0, 0, 0).alpha(0.62))
        .center()
        .child(rune::icon(&icons::SEGUIR, 12.0).color(Color::srgb_u8(255, 255, 255)))
        .inert()
}

/// Lo que va en las esquinas de una portada: su clase, si hay varias, y cómo de grande es.
fn arriba(s: &State, t: &Tarjeta) -> [Option<String>; 2] {
    let medida = t.millones.map(parametros);
    let clase = (mezcla(s) || medida.is_none()).then(|| t.clase.nombre().to_owned());
    [clase, medida]
}

/// «8.000 millones» de parámetros, como lo escribe todo el mundo: `8B`.
fn parametros(millones: f64) -> String {
    if millones >= 1_000.0 {
        let miles = (millones / 100.0).round() / 10.0;
        format!("{}B", formato::decimal(miles))
    } else {
        format!("{millones:.0}M")
    }
}

// ------------------------------------------------------------------------------------------------ ficha

/// La ficha del modelo abierto, si la hay. `solo`: ocupa la pantalla.
pub(super) fn ficha(s: &State, l: &Lienzo, solo: bool) -> Option<El> {
    let a = explorar::la_del_muro(s)?;
    let t = &a.tarjeta;
    let ancho = if solo {
        ancho_panel(s, l)
    } else {
        s.ancho_detalle
    } - 2.0 * margen(l);
    let barra = |l: &Lienzo| {
        barra_de_ficha(
            l,
            formato::partible(&t.nombre),
            t.nombre.clone(),
            solo.then_some(t!("Volver a los modelos")),
            |s, _| explorar::cerrar_ficha(s),
        )
    };
    let clave = t.clave();
    let hoja = col()
        .key(format!("hoja-{}", t.clave()))
        .w_full()
        .px(margen(l))
        .pb(24.0)
        .gap(18.0)
        .scroll(rune::ScrollSpec::default())
        .child(de_quien(s, l, a, &clave, ancho))
        .children(super::escrito::sin_traducir(s, l, &clave))
        .children(partes(s, l, a, ancho));
    Some(
        ficha_con_barra(l, barra, hoja)
            .key("ficha-modelo")
            .role("region")
            .label(crate::idioma::dicho(tf!("Detalle de {}", t.nombre))),
    )
}

fn partes(s: &State, l: &Lienzo, a: &Abierta, ancho: f32) -> Vec<El> {
    let t = &a.tarjeta;
    let mut partes = Vec::new();
    partes.push(galeria(s, l, a, ancho));
    partes.push(parrafo(l, t.clase.que_hace(), 0));
    match &a.contenido {
        Contenido::Llega => {
            partes.push(
                row()
                    .key("ficha-llega")
                    .gap(8.0)
                    .items_center()
                    .role("status")
                    .child(olita(l))
                    .child(dato(l, t!("Mirando qué hay que descargar"))),
            );
            return partes;
        }
        Contenido::Fallo(motivo) => {
            partes.push(
                col()
                    .key("ficha-fallo")
                    .w_full()
                    .gap(10.0)
                    .child(
                        estado(l, &icons::ALERTA, motivo.clone(), l.tk.warn)
                            .live_region(LiveRegion::Polite),
                    )
                    .child(
                        row()
                            .gap(8.0)
                            .child(
                                Button::new(t!("Volver a intentarlo"))
                                    .on_press(explorar::pedir_ficha)
                                    .build(&l.k)
                                    .key("repetir-ficha"),
                            )
                            .child(ver_en_su_web(l, t)),
                    ),
            );
            return partes;
        }
        Contenido::Esta(_) => {}
    }
    let Some(version) = a.version() else {
        return partes;
    };
    partes.push(bajarlo(s, l, a, version));
    partes.extend(opciones(s, l, a, version));
    partes.extend(disparadores(l, version));
    if let Some(receta) = a.muestras().get(a.muestra).and_then(|m| m.receta.as_ref()) {
        partes.push(como_se_hizo(l, receta));
    }
    partes.extend(que_cuenta(s, l, a, version, &t.clave()));
    partes.extend(etiquetas(l, a));
    partes.push(permisos(l, t));
    partes.push(mas_datos(l, a, version));
    partes
}

/// Qué es, de quién y dónde está. Al autor se va pulsándolo, y al lado se traduce la ficha entera.
fn de_quien(s: &State, l: &Lienzo, a: &Abierta, clave: &str, ancho: f32) -> El {
    let t = &a.tarjeta;
    let (sitio, autor) = (t.sitio, t.autor.clone());
    // De lo suyo no se sale para volver a lo mismo.
    let ya_es_suyo = s.explorar.filtros.autor.as_ref() == Some(&(sitio, autor.clone()))
        && a.de_resultado.is_none();
    let suelto = |texto: String| dato(l, texto).shrink_by(0.0);
    let autor_dicho = text(formato::partible(&autor))
        .font(l.k.ty.text_small_medium)
        .color(l.tk.tinta[0])
        .truncate();
    let del_autor = if autor.is_empty() || ya_es_suyo {
        autor_dicho
            .shrink_by(0.0)
            .max_w(super::escrito::para_el_autor(l, ancho))
    } else {
        el().key("de-su-autor")
            .diana()
            .role("button")
            .label(crate::idioma::dicho(tf!("Ver todo lo de {autor}")))
            .help(crate::idioma::dicho(tf!("Ver todo lo de {autor}")))
            .shrink_by(0.0)
            .max_w(super::escrito::para_el_autor(l, ancho))
            .radius(l.tk.r_chip)
            .press_scale(0.98)
            .on_press(move |s: &mut State| explorar::de_su_autor(s, sitio, &autor))
            .child(autor_dicho)
    };
    let mut que_es = format!("{} ·", t.clase.nombre());
    if t.adultos {
        que_es = format!("{} · {que_es}", t!("Para adultos"));
    }
    let origen = a.clone();
    row()
        .key("de-quien")
        .w_full()
        .min_h(l.k.text_size(24.0))
        .gap(5.0)
        .items_center()
        .child(suelto(que_es))
        .child(del_autor)
        .child(
            dato(l, format!("· {}", t.sitio.nombre()))
                .truncate()
                .shrink_by(1.0),
        )
        .child(el().grow(1.0))
        .children(super::escrito::traducir(
            s,
            l,
            clave,
            a.ajena,
            ancho < super::escrito::ESTRECHA,
            move || origen.textos(),
        ))
}

/// Lo que se enseña del modelo de un resultado, y en qué mitad va cuando la ficha ocupa el panel. Con `boton`, ese es el de
/// descargar.
pub(super) fn del_resultado(
    s: &State,
    l: &Lienzo,
    a: &Abierta,
    (clave, ancho, entera): (&str, f32, bool),
    boton: Option<El>,
) -> Vec<(Lado, El)> {
    use Lado::{Decidir, Mirar};
    let t = &a.tarjeta;
    let mut partes = vec![(Mirar, de_quien(s, l, a, clave, ancho))];
    partes.extend(super::escrito::sin_traducir(s, l, clave).map(|p| (Mirar, p)));
    partes.push((
        Mirar,
        if entera {
            fila_de_ejemplos(s, l, a, ancho)
        } else {
            galeria(s, l, a, ancho)
        },
    ));
    let de_decidir = if entera {
        super::buscar::mitades(s, l)[1]
    } else {
        ancho
    };
    let tira = super::vistazo::tira(l, &cifras(s, a), Some(de_decidir));
    partes.extend(tira.map(|p| (Decidir, p)));
    let Some(version) = a.version() else {
        partes.extend(boton.map(|b| (Decidir, b)));
        return partes;
    };
    partes.push((Decidir, boton.unwrap_or_else(|| bajarlo(s, l, a, version))));
    partes.extend(lista_de_versiones(s, l, a).map(|p| (Decidir, p)));
    partes.extend(tamanos(s, l, a, version).map(|p| (Decidir, p)));
    partes.extend(disparadores(l, version).map(|p| (Decidir, p)));
    if let Some(receta) = a.muestras().get(a.muestra).and_then(|m| m.receta.as_ref()) {
        partes.push((Mirar, como_se_hizo(l, receta)));
    }
    partes.extend(
        que_cuenta(s, l, a, version, clave)
            .into_iter()
            .map(|p| (Mirar, p)),
    );
    partes.extend(etiquetas(l, a).map(|p| (Mirar, p)));
    partes.push((Decidir, permisos(l, t)));
    partes.push((Decidir, mas_datos(l, a, version)));
    partes
}

/// En qué mitad de la ficha entera va algo: a la izquierda lo que se mira y se lee, y a la derecha lo que ayuda a decidir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lado {
    Mirar,
    Decidir,
}

/// Lo que ocupa, si cabe, cuánta gente lo ha bajado y a cuánta le gusta.
fn cifras(s: &State, a: &Abierta) -> Vec<Cifra> {
    let t = &a.tarjeta;
    let o = a.elegida();
    let ocupa = o.and_then(Opcion::tamano).or(t.ocupa);
    // Antes de saber de qué está hecho, por lo que ocupa: es lo mismo que decía la lista.
    let suyo = o.map(|o| o.encaje(t.clase, explorar::equipo(s)));
    let suyo = suyo.or_else(|| explorar::equipo(s).map(|e| t.encaje(e)));
    let cabe = match suyo {
        Some(Encaje::Bien) => t!("Cabe en tu Mac"),
        Some(Encaje::Justo) => t!("Cabe justo"),
        Some(Encaje::No) => t!("No cabe en tu Mac"),
        _ => t!("Tamaño"),
    };
    let cuantas = |n: u64, de: &str| (n > 0).then(|| Cifra::nueva(formato::cantidad(n), de));
    ocupa
        .map(|bytes| Cifra::nueva(formato::tamano(bytes), cabe).a_su_medida())
        .into_iter()
        .chain(cuantas(t.bajadas, t!("Descargas")))
        .chain(cuantas(t.gusta, t!("Me gusta")))
        .collect()
}

/// Sus versiones, una debajo de otra: con qué funciona, de cuándo es y lo que ocupa cada una.
fn lista_de_versiones(s: &State, l: &Lienzo, a: &Abierta) -> Option<El> {
    const DE_ENTRADA: usize = 4;
    let lista = &a.ficha()?.versiones;
    if lista.len() < 2 {
        return None;
    }
    // La que se mira se ve siempre.
    let caben = if a.con_todas || a.version >= DE_ENTRADA {
        lista.len()
    } else {
        lista.len().min(DE_ENTRADA)
    };
    let equipo = explorar::equipo(s);
    let filas = lista.iter().take(caben).enumerate().map(|(i, v)| {
        let puesta = i == a.version;
        let o = v
            .opciones
            .iter()
            .find(|o| o.recomendada)
            .or(v.opciones.first());
        let ocupa = o
            .and_then(Opcion::tamano)
            .map(formato::tamano)
            .unwrap_or_default();
        let encaje = o.map_or(Encaje::NoSeSabe, |o| o.encaje(a.tarjeta.clase, equipo));
        let palabra = palabra_de(encaje);
        let (icono, color) = de_encaje(l, encaje);
        let base = v.base.as_ref().map(|b| tf!("Para {b}"));
        let detalle: Vec<String> = base
            .into_iter()
            .chain(v.fecha.map(formato::fecha_publicada))
            .collect();
        let detalle = detalle.join(" · ");
        let fila = row()
            .key(format!("version-{i}"))
            .role("radio")
            .checked(puesta)
            .label(crate::idioma::dicho(format!(
                "{}, {detalle}, {ocupa}",
                v.nombre
            )))
            .w_full()
            .px(10.0)
            .py(l.aire(7.0))
            .gap(10.0)
            .items_center()
            .radius(l.tk.r_ctl)
            .on_press(move |s: &mut State| explorar::elegir_version(s, i))
            .child(
                col()
                    .min_w(0.0)
                    .grow(1.0)
                    .gap(1.0)
                    .child(
                        text(v.nombre.clone())
                            .font(l.k.ty.ui_medium)
                            .color(l.tk.tinta[0])
                            .truncate(),
                    )
                    .children((!detalle.is_empty()).then(|| dato(l, detalle))),
            )
            .child(
                col()
                    .items_end()
                    .shrink_by(0.0)
                    .gap(1.0)
                    .child(
                        text(ocupa)
                            .font(l.k.ty.ui)
                            .font_features([(*b"tnum", 1)])
                            .color(l.tk.tinta[1]),
                    )
                    // Lo normal es que quepa: solo se dice lo que hay que saber.
                    .children((!palabra.is_empty() && encaje != Encaje::Bien).then(|| {
                        row()
                            .gap(4.0)
                            .items_center()
                            .children(icono.map(|x| rune::icon(x, 12.0).color(color)))
                            .child(dato(l, palabra))
                    })),
            );
        if puesta {
            fila.fill(l.tk.fill[2])
        } else {
            fila.hover_fill(l.tk.fill[0])
        }
    });
    let cuantas = lista.len();
    let todas = (caben < cuantas).then(|| {
        Button::new(crate::idioma::dicho(tf!("Ver las {cuantas}")))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(|s: &mut State| {
                if let Some(a) = &mut s.explorar.ficha {
                    a.con_todas = true;
                }
            })
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Ver las {cuantas} versiones")))
            .key("todas-las-versiones")
    });
    Some(
        con_boton(
            l,
            t!("Versiones"),
            todas,
            superficie(l).px(4.0).py(4.0).child(
                col()
                    .role("radiogroup")
                    .label(t!("Versiones"))
                    .w_full()
                    .gap(2.0)
                    .children(filas),
            ),
        )
        .key("versiones-del-modelo"),
    )
}

/// Los tamaños de una versión, si hay más de uno.
fn tamanos(s: &State, l: &Lienzo, a: &Abierta, version: &Version) -> Option<El> {
    if version.opciones.len() < 2 {
        return None;
    }
    let elegida = a.elegida().map(|o| o.nombre.clone());
    let filas = version.opciones.iter().enumerate().map(|(i, o)| {
        let puesta = elegida.as_deref() == Some(o.nombre.as_str());
        una_opcion(s, l, a.tarjeta.clase, i, o, puesta)
    });
    let lista = col()
        .role("radiogroup")
        .label(t!("Tamaños"))
        .w_full()
        .gap(2.0)
        .children(filas);
    Some(titulado(l, t!("Elige cuál"), lista).key("tamanos"))
}

/// Con qué lo clasifica su autor: cada una busca lo que la lleva. Y lo que se comenta, que está en su web.
fn etiquetas(l: &Lienzo, a: &Abierta) -> Option<El> {
    let f = a.ficha()?;
    if f.etiquetas.is_empty() && f.comentarios.is_none() {
        return None;
    }
    let una = |(i, texto): (usize, &String)| {
        let suya = texto.clone();
        el().key(format!("etiqueta-{i}"))
            .diana()
            .role("button")
            .label(crate::idioma::dicho(tf!("Buscar {texto}")))
            .px(10.0)
            .py(4.0)
            .max_w_full()
            .radius(l.tk.r_chip)
            .fill(l.tk.fill[1])
            .hover_fill(l.tk.fill[2])
            .press_scale(0.97)
            .on_press(move |s: &mut State| explorar::por_etiqueta(s, &suya))
            .child(
                rune::text(texto.clone())
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[0])
                    .truncate(),
            )
    };
    let sitio = a.tarjeta.sitio.nombre();
    let comentarios = f.comentarios.map(|n| {
        let dicho = if n == 1 {
            t!("Un comentario").to_owned()
        } else {
            tf!("{} comentarios", formato::cantidad(n))
        };
        row()
            .key("comentarios")
            .w_full()
            .gap(8.0)
            .items_center()
            .child(dato(l, dicho.clone()))
            .child(
                super::buscar::boton_web(
                    l,
                    &tf!("Ver en {}", sitio),
                    format!("{}#comments", a.tarjeta.web),
                    "ver-comentarios",
                )
                // Más abajo hay otro que lleva a su página: de oídas, este dice a qué va.
                .label(crate::idioma::dicho(format!(
                    "{}: {dicho}",
                    tf!("Ver en {}", sitio)
                ))),
            )
    });
    Some(
        col()
            .key("etiquetas")
            .w_full()
            .gap(8.0)
            .children((!f.etiquetas.is_empty()).then(|| {
                row()
                    .role("group")
                    .label(t!("Etiquetas"))
                    .w_full()
                    .gap(6.0)
                    .flex_wrap()
                    .children(f.etiquetas.iter().enumerate().map(una))
            }))
            .children(comentarios),
    )
}

fn parrafo(l: &Lienzo, texto: &str, tinta: usize) -> El {
    text(formato::juntas(texto))
        .font(l.k.ty.ui)
        .color(l.tk.tinta[tinta])
        .wrap()
        .w_full()
}

/// Lo que puede faltarle a una imagen para llenar su hueco sin que se note el recorte.
const CASI: f32 = 0.03;

/// Los ejemplos, o su portada si no tiene ninguno.
/// Lo que miden las pequeñas con su marco.
const ALTO_DE_LAS_PEQUENAS: f32 = MINIATURA + 4.0;

fn galeria(s: &State, l: &Lienzo, a: &Abierta, ancho: f32) -> El {
    let muestras = a.muestras();
    // Lo de un resultado llega después de abrirse: su hueco mide lo mismo antes, mientras y después, y nada salta.
    let fijo = a
        .de_resultado
        .is_some()
        .then(|| (ancho * 1.12).clamp(200.0, EJEMPLO));
    let Some(actual) = muestras.get(a.muestra).or_else(|| muestras.first()) else {
        let Some(alto) = fijo.filter(|_| a.tarjeta.tiene_ejemplos()) else {
            return portada(s, l, &a.tarjeta, [ancho, FRANJA], RADIO);
        };
        // Debajo irán las pequeñas: su sitio también se guarda.
        return col()
            .w_full()
            .gap(8.0)
            .child(portada(s, l, &a.tarjeta, [ancho, alto], RADIO))
            .children(
                matches!(a.contenido, Contenido::Llega).then(|| el().h(ALTO_DE_LAS_PEQUENAS)),
            );
    };
    let alto =
        fijo.unwrap_or_else(|| (ancho / actual.proporcion.unwrap_or(1.0)).clamp(120.0, EJEMPLO));
    let se_ensena = a.se_ensena(s, a.muestra);
    let url = &actual.grande;
    preparar_vecinas(s, a);
    let (suya, titulo) = (url.clone(), a.tarjeta.nombre.clone());
    let grande = Galeria {
        clave: "ejemplo-grande",
        // La pequeña ya se tiene: se ve hasta que llega.
        dibujo: foto_en(
            s,
            l,
            &a.tarjeta,
            actual,
            [ancho, alto],
            RADIO,
            se_ensena,
            // En un hueco que no tiene su forma, recortada parecería otra al llegar la grande.
            if fijo.is_some() {
                SurfaceFit::Fit
            } else {
                SurfaceFit::Fill
            },
        ),
        imagen: caratulas::ejemplo_grande(s, url).filter(|_| se_ensena),
        perdida: se_ensena && caratulas::ejemplo_perdido(s, url),
        llena: actual
            .proporcion
            .is_some_and(|p| (p * alto / ancho - 1.0).abs() < CASI),
        // Los de la pequeña, que son los mismos: al llegar la grande no cambian.
        orillas: s.caratulas.orillas(&actual.mini, false),
        alto,
        indice: a.muestra,
        total: muestras.len(),
        mover: mover_ejemplo,
        ampliar: Box::new(move |s| abrir_en_grande(s, &suya, &titulo)),
    }
    .pintar(l);
    let grande = match cuadro_de(s, a, a.muestra) {
        Some((cuadro, sonido)) => {
            // Entero dentro del hueco, aunque el hueco no tenga su forma.
            let p = actual.proporcion.unwrap_or(ancho / alto);
            let suyo = ancho.min(alto * p);
            let medidas = [suyo, suyo / p];
            grande
                .child(
                    se_mueve(cuadro, medidas[0], medidas[1])
                        .absolute((ancho - medidas[0]) / 2.0, (alto - medidas[1]) / 2.0),
                )
                .child(boton_de_sonido(l, sonido).absolute(ancho - 40.0, alto - 40.0))
        }
        None => grande,
    };
    let tira = (muestras.len() > 1).then(|| {
        row()
            .key("ejemplos")
            .role("group")
            .label(t!("Ejemplos"))
            .w_full()
            .gap(6.0)
            .deslizar_de_lado()
            .children(muestras.iter().enumerate().map(|(i, m)| {
                let elegida = i == a.muestra;
                let lado = [MINIATURA, MINIATURA];
                let mut mini = foto(s, l, &a.tarjeta, m, lado, l.tk.r_chip, a.se_ensena(s, i));
                if m.video.is_some() {
                    mini = mini.child(senal_de_video(l).absolute(4.0, MINIATURA - 26.0));
                }
                el().key(format!("ejemplo-{i}"))
                    .role("button")
                    .label(crate::idioma::dicho(tf!("Ver el ejemplo {}", i + 1)))
                    .checked(elegida)
                    .px(2.0)
                    .py(2.0)
                    .radius(l.tk.r_ctl)
                    .border(
                        2.0,
                        if elegida {
                            l.tk.accent
                        } else {
                            Color::TRANSPARENT
                        },
                    )
                    .press_scale(0.96)
                    .on_press(move |s: &mut State| {
                        if let Some(a) = &mut s.explorar.ficha {
                            a.muestra = i;
                            a.en_movimiento = false;
                        }
                    })
                    .child(mini)
            }))
    });
    col()
        .w_full()
        .gap(8.0)
        .child(si_se_ve(grande))
        .children(aviso_de_tapado(s, l, se_ensena))
        .children(boton_de_mover(s, l, a))
        .children(tira)
}

/// Al salir su galería de la vista, su vídeo se para; al volver, sigue.
fn si_se_ve(pieza: El) -> El {
    pieza.on_visible(|s: &mut State, se_ve: bool, _: &mut Tx| {
        if let Some(a) = &mut s.explorar.ficha {
            a.fuera = !se_ve;
        }
    })
}

/// Pide la que se ve y las de al lado, para que al pasar ya estén. La que se ve, la última: es la primera que se trae.
fn preparar_vecinas(s: &State, a: &Abierta) {
    let muestras = a.muestras();
    let cuantas = muestras.len();
    if cuantas == 0 {
        return;
    }
    let vecinas = [
        (a.muestra + cuantas - 1) % cuantas,
        (a.muestra + 1) % cuantas,
        a.muestra,
    ];
    for i in vecinas {
        if let Some(m) = muestras.get(i).filter(|_| a.se_ensena(s, i)) {
            let adulta = a.tarjeta.adultos || m.adulta;
            let _ = s
                .caratulas
                .ejemplo(SourceKind::Civitai, &m.grande, true, adulta);
        }
    }
}

/// El vídeo de ese ejemplo, si ya se mueve, y si se oye.
fn cuadro_de<'a>(s: &'a State, a: &Abierta, i: usize) -> Option<(&'a rune::NativeSurface, bool)> {
    let video = a.muestras().get(i)?.video.as_deref()?;
    let cuadro = previa::superficie(s, video).filter(|_| a.se_ensena(s, i))?;
    Some((cuadro, previa::suena(s, video).unwrap_or_default()))
}

/// Un vídeo empieza callado. Oírlo se pide aquí.
fn boton_de_sonido(l: &Lienzo, suena: bool) -> El {
    let (icono, nombre) = if suena {
        (&icons::VOLUMEN, t!("Quitar el sonido"))
    } else {
        (&icons::SILENCIO, t!("Oír el vídeo"))
    };
    el().w(32.0)
        .h(32.0)
        .center()
        .radius(l.tk.r_ctl)
        .fill(l.tk.bg[2])
        .border(1.0, l.tk.line[2])
        .child(
            IconButton::new(icono)
                .variant(IconButtonVariant::GhostMuted)
                .label(crate::idioma::dicho(nombre))
                .on_press(|s: &mut State| previa::alternar_sonido(s))
                .build(&l.k)
                .key("sonido-del-ejemplo"),
        )
}

/// Por qué no se ve un ejemplo, y cómo verlo.
fn aviso_de_tapado(s: &State, l: &Lienzo, se_ensena: bool) -> Option<El> {
    if se_ensena {
        return None;
    }
    let guardado = crate::candado::tapado(s);
    let abierta = s.explorar.ficha.as_ref();
    let de_civitai = abierta.is_some_and(|a| a.tarjeta.sitio == Sitio::Civitai);
    let dicho = if crate::adultos::apagado(s) && !de_civitai {
        *crate::adultos::APAGADO
    } else if guardado {
        t!("Es para adultos y está guardado con Touch ID")
    } else {
        t!("Su autor lo marca para adultos")
    };
    let destapar = Button::new(t!("Verlo"))
        .icon(&icons::OJO)
        .on_press(|s: &mut State| {
            if let Some(a) = &mut s.explorar.ficha {
                a.destapada = true;
            }
        })
        .build(&l.k)
        .key("destapar-ejemplos");
    Some(
        row()
            .key("ejemplo-tapado")
            .w_full()
            .gap(12.0)
            .items_center()
            .child(dato(l, dicho).max_lines(0).min_w(0.0).grow(1.0))
            .children((!guardado).then_some(destapar)),
    )
}

/// Con «Reducir movimiento» nada se mueve sin pedirlo, y por Tor no se trae.
fn boton_de_mover(s: &State, l: &Lienzo, a: &Abierta) -> Option<El> {
    let actual = a.muestras().get(a.muestra)?;
    let a_peticion = s.oceano.quieto.get() || s.preferencias.privada;
    let falta =
        actual.video.is_some() && a.se_ensena(s, a.muestra) && a_peticion && !a.en_movimiento;
    falta.then(|| {
        row().child(
            Button::new(t!("Ver el vídeo"))
                .icon(&icons::SEGUIR)
                .on_press(|s: &mut State| {
                    if let Some(a) = &mut s.explorar.ficha {
                        a.en_movimiento = true;
                    }
                })
                .build(&l.k)
                .key("ver-video-de-ejemplo"),
        )
    })
}

/// La clave de la fila de ejemplos, para llevarla a uno.
const FILA: &str = "fila-de-ejemplos";

/// Con la ficha entera, los ejemplos en fila y a la misma altura: el siguiente asoma. Solo existen los que se ven y sus
/// vecinos, así que da igual que sean tres o doscientos.
fn fila_de_ejemplos(s: &State, l: &Lienzo, a: &Abierta, ancho: f32) -> El {
    let alto = (l.alto * 0.5).clamp(220.0, 460.0).round();
    let muestras = a.muestras();
    if muestras.is_empty() {
        let alto = if a.tarjeta.tiene_ejemplos() {
            alto
        } else {
            FRANJA
        };
        return portada(s, l, &a.tarjeta, [ancho, alto], RADIO);
    }
    let total = muestras.len();
    let media = muestras
        .iter()
        .map(|m| ancho_en_fila(m, alto, ancho))
        .sum::<f32>()
        / total as f32;
    let lienzo = l.clone();
    let fila = row()
        .key("ejemplos-en-fila")
        .h_full()
        .gap(8.0)
        .virtual_cols(
            total,
            media,
            |_: &State, i| Cow::Owned(format!("en-fila-{i}")),
            move |s: &State, i| uno_de_la_fila(s, &lienzo, i, [ancho, alto]),
        )
        .on_fully_visible_rows(|s: &mut State, enteras: std::ops::Range<usize>| {
            let Some(a) = &mut s.explorar.ficha else {
                return false;
            };
            // Con los dedos se elige lo que queda a la vista; con las flechas, manda lo elegido mientras se vea.
            if enteras.is_empty() || enteras.contains(&a.muestra) {
                return false;
            }
            a.muestra = enteras.start;
            a.en_movimiento = false;
            true
        });
    let tira = el()
        .key(FILA)
        .w_full()
        .h(alto)
        .radius(RADIO)
        .deslizar_de_lado()
        .child(fila);
    let mandos = (total > 1).then(|| {
        let flecha = |adelante: bool| {
            let (icono, nombre, clave) = if adelante {
                (&icons::DESPLEGAR, t!("Imagen siguiente"), "fila-siguiente")
            } else {
                (&icons::ANTERIOR, t!("Imagen anterior"), "fila-anterior")
            };
            IconButton::new(icono)
                .variant(IconButtonVariant::GhostMuted)
                .label(crate::idioma::dicho(nombre))
                .disabled(if adelante {
                    a.muestra + 1 >= total
                } else {
                    a.muestra == 0
                })
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    mover_en_fila(s, adelante, tx);
                })
                .build(&l.k)
                .key(clave)
        };
        row()
            .key("mandos-de-la-fila")
            .absolute(8.0, alto - 40.0)
            .h(32.0)
            .px(4.0)
            .gap(2.0)
            .items_center()
            .radius(l.tk.r_ctl)
            .fill(l.tk.bg[2])
            .border(1.0, l.tk.line[2])
            .child(flecha(false))
            .child(flecha(true))
            .child(
                text(tf!("{} de {total}", a.muestra + 1))
                    .font(l.k.ty.text_small_medium)
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[0])
                    .px(6.0)
                    .a11y_hidden(),
            )
    });
    let caja = el()
        .key("galeria-entera")
        .w_full()
        .h(alto)
        .role("group")
        .label(t!("Imágenes de muestra"))
        .on_key_preview(
            move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                Key::Left => mover_en_fila(s, false, tx),
                Key::Right => mover_en_fila(s, true, tx),
                _ => false,
            },
        )
        .child(tira)
        .children(mandos);
    col()
        .w_full()
        .gap(8.0)
        .child(si_se_ve(caja))
        .children(aviso_de_tapado(s, l, a.se_ensena(s, a.muestra)))
        .children(boton_de_mover(s, l, a))
}

/// Lo que mide de ancho un ejemplo en la fila: el suyo a esa altura, sin que uno muy apaisado se salga.
fn ancho_en_fila(m: &Muestra, alto: f32, sitio: f32) -> f32 {
    let p = m
        .proporcion
        .filter(|p| p.is_finite() && *p > 0.0)
        .unwrap_or(1.0);
    (alto * p).clamp(alto * 0.4, sitio.max(alto * 0.4)).round()
}

/// ¿Tiene su sitio en la fila la forma de la imagen?
fn cabe_en_fila(m: &Muestra, alto: f32, ancho: f32) -> bool {
    m.proporcion.is_none_or(|p| (alto * p - ancho).abs() < 1.0)
}

fn uno_de_la_fila(s: &State, l: &Lienzo, i: usize, [sitio, alto]: [f32; 2]) -> El {
    let hueco = || el().h(alto).w(1.0);
    let Some(a) = s.explorar.ficha.as_ref() else {
        return hueco();
    };
    let Some(m) = a.muestras().get(i) else {
        return hueco();
    };
    let ancho = ancho_en_fila(m, alto, sitio);
    let se_ensena = a.se_ensena(s, i);
    if se_ensena {
        let adulta = a.tarjeta.adultos || m.adulta;
        let _ = s
            .caratulas
            .ejemplo(SourceKind::Civitai, &m.grande, true, adulta);
    }
    let imagen = caratulas::ejemplo_grande(s, &m.grande).filter(|_| se_ensena);
    let (suya, titulo) = (m.grande.clone(), a.tarjeta.nombre.clone());
    let total = a.muestras().len();
    let cual = tf!("Imagen {} de {total}", i + 1);
    let mut pieza = el()
        .key(format!("en-fila-{i}"))
        .w(ancho)
        .h(alto)
        .shrink_by(0.0)
        .radius(RADIO)
        .role("button")
        .label(crate::idioma::dicho(tf!("{cual}. Ver en grande")))
        .cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut State| {
            if let Some(a) = &mut s.explorar.ficha {
                a.muestra = i;
            }
            abrir_en_grande(s, &suya, &titulo);
        })
        .child(foto_en(
            s,
            l,
            &a.tarjeta,
            m,
            [ancho, alto],
            RADIO,
            se_ensena,
            // Una muy ancha no cabe a lo alto: se ve entera desde el principio.
            if cabe_en_fila(m, alto, ancho) {
                SurfaceFit::Fill
            } else {
                SurfaceFit::Fit
            },
        ))
        .children(imagen.map(|imagen| {
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .radius(RADIO)
                .inert()
                .pixels_fit(imagen.pixels(), SurfaceFit::Fit)
        }));
    if m.video.is_some() {
        pieza = match cuadro_de(s, a, i).filter(|_| i == a.muestra) {
            Some((cuadro, sonido)) => pieza
                .child(se_mueve(cuadro, ancho, alto))
                .child(boton_de_sonido(l, sonido).absolute(ancho - 40.0, alto - 40.0)),
            None => pieza.child(senal_de_video(l).absolute(ancho - 34.0, alto - 34.0)),
        };
    }
    pieza
}

/// Al de al lado en la fila, sin dar la vuelta: en una fila, lo de antes del primero no está al final.
fn mover_en_fila(s: &mut State, adelante: bool, tx: &mut Tx) -> bool {
    let Some(a) = &mut s.explorar.ficha else {
        return false;
    };
    let ultima = a.muestras().len().saturating_sub(1);
    let a_cual = if adelante {
        (a.muestra + 1).min(ultima)
    } else {
        a.muestra.saturating_sub(1)
    };
    if a_cual == a.muestra {
        return false;
    }
    a.muestra = a_cual;
    a.en_movimiento = false;
    tx.scroll_into_view_in(FILA, format!("en-fila-{a_cual}"));
    true
}

/// Al de al lado, dando la vuelta.
fn mover_ejemplo(s: &mut State, adelante: bool) -> bool {
    let Some(a) = &mut s.explorar.ficha else {
        return false;
    };
    let cuantos = a.muestras().len();
    if cuantos < 2 {
        return false;
    }
    a.muestra = (a.muestra + if adelante { 1 } else { cuantos - 1 }) % cuantos;
    a.en_movimiento = false;
    true
}

/// El botón, dónde quedará y, si está en marcha, por dónde va.
fn bajarlo(s: &State, l: &Lienzo, a: &Abierta, version: &Version) -> El {
    let t = &a.tarjeta;
    let caja = col().key("bajar-modelo").w_full().gap(8.0);
    if let Some(motivo) = version.cerrada {
        return caja
            .child(estado(l, &icons::ALERTA, motivo, l.tk.warn))
            .child(row().child(ver_en_su_web(l, t)));
    }
    let Some(o) = a.elegida() else {
        return caja.child(parrafo(
            l,
            t!("Trae varias piezas y cada programa usa las suyas. Elige abajo cuál quieres."),
            1,
        ));
    };
    let clave = bajar::clave(t, &version.id, o);
    if let Some(b) = s.explorar.bajadas.get(&clave) {
        return en_marcha(s, l, &clave, b, caja);
    }
    let tiene = s
        .explorar
        .sitios
        .as_ref()
        .and_then(|x| x.quien_lo_tiene(t, o));
    if let Some(d) = tiene {
        let ruta = d.raiz.clone();
        return caja
            .child(estado(
                l,
                &icons::HECHO,
                tf!("Ya lo tienes en {}", d.programa.nombre()),
                l.tk.ok,
            ))
            .child(
                row().child(
                    Button::new(t!("Abrir la carpeta"))
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            crate::entregar::abrir_carpeta(s, &ruta, tx);
                        })
                        .build(&l.k)
                        .key("abrir-carpeta-modelo"),
                ),
            );
    }
    let sin_disco = bajar::falta_disco(s);
    let falta_cuenta = t.condiciones.is_some() && !cuentas::lista(s, t.sitio);
    let sitio = t.sitio;
    // Mientras no se pueda bajar, el botón es el que lo resuelve; lo que pesa se dice debajo.
    let falta = t.condiciones.filter(|_| falta_cuenta);
    let nombre = match (falta, o.tamano()) {
        (Some(Condiciones::ConPermiso), _) => tf!("Pedir permiso en {}", sitio.nombre()),
        (Some(Condiciones::AlMomento), _) => tf!("Aceptar condiciones en {}", sitio.nombre()),
        (None, Some(bytes)) => tf!("Descargar · {}", formato::tamano(bytes)),
        (None, None) => t!("Descargar").to_owned(),
    };
    let dicho = if falta.is_some() {
        format!("{nombre}: {}", t.nombre)
    } else {
        tf!("Descargar {}", t.nombre)
    };
    let boton = Button::new(crate::idioma::dicho(&nombre))
        .icon(if falta.is_some() {
            &icons::ABRIR
        } else {
            &icons::DESCARGA
        })
        .control_size(rune_kit::ControlSize::Large)
        .skin(principal(&l.k, &l.tk))
        .disabled(sin_disco.is_some())
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if falta_cuenta {
                if let Some(a) = &mut s.explorar.ficha {
                    a.al_conectar = true;
                }
                cuentas::conectar(s, sitio, tx);
            } else {
                bajar::pedir(s);
            }
        })
        .build(&l.k)
        .label(crate::idioma::dicho(dicho))
        .key("descargar-modelo")
        .w_full();
    let mut caja = caja.child(boton);
    if let Some(disco) = sin_disco {
        caja = caja.child(
            estado(
                l,
                &icons::DISCO_FUERA,
                tf!(
                    "{}. Conéctalo, o elige tú otro sitio para este",
                    bajar::sin_disco(&disco)
                ),
                l.tk.warn,
            )
            .live_region(LiveRegion::Polite),
        );
    }
    if let Some(c) = t.condiciones {
        let pesa = o
            .tamano()
            .filter(|_| falta_cuenta)
            .map_or_else(String::new, |b| tf!(" Pesa {}.", formato::tamano(b)));
        let que = match (c, falta_cuenta) {
            (Condiciones::ConPermiso, true) => t!("Su autor tiene que aceptarte.").to_owned(),
            (Condiciones::ConPermiso, false) => {
                tf!("Su autor tiene que haberte aceptado en {}.", sitio.nombre())
            }
            (Condiciones::AlMomento, true) => {
                t!("Undaload te lleva, y al volver sigue sola.").to_owned()
            }
            (Condiciones::AlMomento, false) => tf!(
                "Hay que haber aceptado sus condiciones en {}, con tu cuenta.",
                sitio.nombre()
            ),
        };
        caja = caja.child(parrafo(l, &format!("{que}{pesa}"), 1).key("que-falta-para-bajarlo"));
    }
    if o.con_pickle() {
        caja = caja.child(estado(
            l,
            &icons::ALERTA,
            t!("Está en un formato antiguo que puede ejecutar cosas al abrirse. Se mira por dentro antes de ponerlo en su sitio"),
            l.tk.warn,
        ));
    }
    caja = caja.children(de_la_pareja(l, o));
    if o.con_codigo {
        caja = caja.child(estado(
            l,
            &icons::ALERTA,
            t!("Los programas que lo abren ejecutan código de su autor, que Undaload no descarga"),
            l.tk.warn,
        ));
    }
    caja.child(donde(s, l))
}

/// De los que van en pareja, que hacen falta los dos, y si aquí falta uno, cuál.
pub(super) fn de_la_pareja(l: &Lienzo, o: &Opcion) -> Option<El> {
    Some(match o.pareja()? {
        Pareja::Entera => parrafo(
            l,
            t!("Van en pareja: uno empieza el vídeo y el otro lo termina. Se descargan los dos"),
            1,
        ),
        Pareja::Falta(cual) => estado(
            l,
            &icons::ALERTA,
            match cual {
                Ruido::Alto => {
                    t!("Va en pareja con el de ruido alto (high noise), que no está en este tamaño")
                }
                Ruido::Bajo => {
                    t!("Va en pareja con el de ruido bajo (low noise), que no está en este tamaño")
                }
            },
            l.tk.warn,
        ),
    })
}

/// En qué programa queda, y cómo cambiarlo.
fn donde(s: &State, l: &Lienzo) -> El {
    let Some(d) = bajar::destino(s) else {
        return el();
    };
    let elegir = destinos(s).map(|x| x.build_trigger(&l.k).key("elegir-destino"));
    let mut fila = row().w_full().gap(8.0).items_center().flex_wrap();
    fila = match elegir {
        Some(selector) => fila.child(dato(l, t!("Se deja en"))).child(selector),
        None => fila.child(dato(l, tf!("Se deja en {}", nombre_de(&d)))),
    };
    let fila = fila.child(
        Button::new(t!("Otra carpeta…"))
            .control_size(rune_kit::ControlSize::Small)
            .on_press(|_: &mut State, tx: &mut Tx| explorar::otra_carpeta(tx))
            .build(&l.k)
            .key("otra-carpeta-modelos"),
    );
    let draw_things = s.explorar.sitios.as_ref().is_some_and(|x| x.draw_things)
        && s.explorar
            .ficha
            .as_ref()
            .is_some_and(|a| matches!(a.tarjeta.clase, Clase::Imagen | Clase::Video | Clase::Lora));
    col().w_full().gap(6.0).child(fila).children(draw_things.then(|| {
        parrafo(
            l,
            t!("Para Draw Things, cuando acabe impórtalo desde su menú de modelos: nadie más puede ponérselos."),
            2,
        )
    }))
}

fn nombre_de(d: &Destino) -> String {
    use undaload_engines::destinos::Programa;
    match d.programa {
        Programa::Carpeta => format!(
            "{} ({})",
            d.programa.nombre(),
            formato::ruta_visible(&d.raiz)
        ),
        _ => d.programa.nombre().to_owned(),
    }
}

/// El desplegable de sitios donde dejarlo, si hay más de uno.
fn destinos(s: &State) -> Option<Select> {
    let a = s.explorar.ficha.as_ref()?;
    let o = a.elegida()?;
    let sirven: Vec<Destino> = s
        .explorar
        .sitios
        .as_ref()?
        .para(&a.tarjeta, o)
        .into_iter()
        .cloned()
        .collect();
    if sirven.len() < 2 {
        return None;
    }
    let nombres: Vec<String> = sirven.iter().map(nombre_de).collect();
    let actual = bajar::destino(s).map(|d| nombre_de(&d));
    let valores = nombres.clone();
    let puesta = nombres
        .iter()
        .position(|n| Some(n) == actual.as_ref())
        .unwrap_or(0);
    Some(
        Select::new("explorar-destino", &nombres)
            .label(t!("Dónde dejarlo"))
            .appearance(SelectAppearance::Field)
            .width(210.0)
            .current(actual.as_deref())
            .open(s.selectores.abierto == Some("explorar-destino"))
            .on_toggle_tx(move |s: &mut State, tx: &mut Tx| {
                alternar_lista(s, tx, "explorar-destino", puesta)
            })
            .on_close(|s: &mut State| s.selectores.abierto = None)
            .on_choose(move |s: &mut State, valor: &str, _| {
                s.selectores.abierto = None;
                let cual = valores.iter().position(|v| v == valor);
                if let (Some(i), Some(a)) = (cual, &mut s.explorar.ficha) {
                    a.destino = sirven.get(i).cloned();
                }
            }),
    )
}

fn en_marcha(s: &State, l: &Lienzo, clave: &str, b: &bajar::Bajada, caja: El) -> El {
    let suya = clave.to_owned();
    let frase = |dicho: String| {
        row()
            .w_full()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(
                text(dicho)
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[1])
                    .wrap()
                    .min_w(0.0)
                    .grow(1.0)
                    .live_region(LiveRegion::Polite),
            )
    };
    let en_descargas = Button::new(t!("Ver en Descargas"))
        .on_press(|s: &mut State| s.ir_a(Pantalla::Descargas))
        .build(&l.k)
        .key("modelo-en-descargas");
    match &b.fase {
        Fase::Bajando => {
            if let Some((falta, pagina)) = bajar::falta(s, b) {
                return caja
                    .child(
                        estado(l, &icons::ALERTA, falta.frase(), l.tk.warn)
                            .live_region(LiveRegion::Polite),
                    )
                    .child(row().child(super::cuentas::boton(
                        l,
                        *falta,
                        pagina.clone(),
                        &b.que.titulo,
                        "ficha",
                    )));
            }
            if let Some(motivo) = bajar::parada(s, b) {
                return caja
                    .child(
                        estado(l, &icons::ALERTA, motivo, l.tk.warn).live_region(LiveRegion::Polite),
                    )
                    .child(row().child(en_descargas));
            }
            let parte = bajar::avance(s, b);
            let dicho = match parte {
                Some(p) if p >= 1.0 => t!("Comprobando que no traiga nada malo").to_owned(),
                Some(p) => tf!("Descargando, {:.0} %", (p * 100.0).floor()),
                None => t!("Empezando a descargar").to_owned(),
            };
            let barra = parte.map(|p| {
                el().w_full()
                    .h(4.0)
                    .radius(2.0)
                    .fill(l.tk.fill[2])
                    .child(el().h(4.0).radius(2.0).w_frac(p).fill(l.tk.accent))
                    .inert()
            });
            caja.child(frase(dicho))
                .children(barra)
                .child(row().child(en_descargas))
        }
        Fase::Poniendo => caja.child(frase(t!("Dejándolo en su sitio").to_owned())),
        Fase::Listo(programa) => caja.child(
            estado(
                l,
                &icons::HECHO,
                tf!("Ya está en {}", programa.nombre()),
                l.tk.ok,
            )
            .live_region(LiveRegion::Polite),
        ),
        Fase::SinGarantias => caja
            .child(
                estado(
                    l,
                    &icons::DUDOSO,
                    t!("Ya está descargado, pero el análisis no lo da por bueno. En Descargas pone por qué"),
                    l.tk.warn,
                )
                .live_region(LiveRegion::Polite),
            )
            .child(
                row().gap(8.0).flex_wrap().child(en_descargas).child(
                    Button::new(t!("Ponerlo de todos modos"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State| bajar::poner_igualmente(s, &suya))
                        .build(&l.k)
                        .key("poner-modelo-igualmente"),
                ),
            ),
        Fase::Fallo(motivo) => {
            let otra = suya.clone();
            caja.child(
                estado(l, &icons::ALERTA, motivo.clone(), l.tk.bad).live_region(LiveRegion::Polite),
            )
            .child(
                row()
                    .gap(8.0)
                    .child(
                        Button::new(t!("Volver a intentarlo"))
                            .on_press(move |s: &mut State| bajar::otra_vez(s, &otra))
                            .build(&l.k)
                            .key("repetir-modelo"),
                    )
                    .child(
                        Button::new(t!("Dejarlo"))
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut State| bajar::dejar(s, &suya))
                            .build(&l.k)
                            .key("dejar-modelo"),
                    ),
            )
        }
    }
}

/// El desplegable de versiones, si hay más de una.
fn versiones(s: &State) -> Option<Select> {
    let a = s.explorar.ficha.as_ref()?;
    let lista = &a.ficha()?.versiones;
    if lista.len() < 2 {
        return None;
    }
    // Dos pueden llamarse igual: el puesto las distingue.
    let nombres: Vec<String> = lista
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let base = v.base.as_deref().unwrap_or_default();
            format!("{}. {} · {base}", i + 1, v.nombre)
        })
        .collect();
    let valores = nombres.clone();
    let puesta = a.version;
    Some(
        Select::new("explorar-version", &nombres)
            .label(t!("Versión"))
            .appearance(SelectAppearance::Field)
            .width(250.0)
            .current(nombres.get(a.version).map(String::as_str))
            .open(s.selectores.abierto == Some("explorar-version"))
            .on_toggle_tx(move |s: &mut State, tx: &mut Tx| {
                alternar_lista(s, tx, "explorar-version", puesta);
            })
            .on_close(|s: &mut State| s.selectores.abierto = None)
            .on_choose(move |s: &mut State, valor: &str, _| {
                s.selectores.abierto = None;
                if let Some(i) = valores.iter().position(|v| v == valor) {
                    explorar::elegir_version(s, i);
                }
            }),
    )
}

fn opciones(s: &State, l: &Lienzo, a: &Abierta, version: &Version) -> Option<El> {
    let selector = versiones(s).map(|v| v.build_trigger(&l.k).key("elegir-version"));
    let varias = version.opciones.len() > 1;
    if selector.is_none() && !varias {
        return None;
    }
    let elegida = a.elegida().map(|o| o.nombre.clone());
    let filas = version.opciones.iter().enumerate().map(|(i, o)| {
        let puesta = elegida.as_deref() == Some(o.nombre.as_str());
        una_opcion(s, l, a.tarjeta.clase, i, o, puesta)
    });
    Some(
        col()
            .key("tamanos")
            .w_full()
            .gap(8.0)
            .children(selector.map(|x| {
                row()
                    .gap(8.0)
                    .items_center()
                    .child(dato(l, t!("Versión")))
                    .child(x)
            }))
            .children(varias.then(|| {
                col()
                    .w_full()
                    .gap(6.0)
                    .child(grupo(l, t!("Elige cuál")))
                    .child(
                        col()
                            .role("radiogroup")
                            .label(t!("Tamaños"))
                            .w_full()
                            .gap(2.0)
                            .children(filas),
                    )
            })),
    )
}

fn una_opcion(s: &State, l: &Lienzo, clase: Clase, i: usize, o: &Opcion, puesta: bool) -> El {
    let encaje = o.encaje(clase, explorar::equipo(s));
    let (icono, color) = de_encaje(l, encaje);
    let palabra = palabra_de(encaje);
    let ocupa = o.tamano().map(formato::tamano).unwrap_or_default();
    let explica = if o.recomendada {
        tf!("La que conviene en tu Mac. {}", o.explicacion)
    } else {
        o.explicacion.to_owned()
    };
    let fila = row()
        .key(format!("opcion-{i}"))
        .role("radio")
        .checked(puesta)
        .label(crate::idioma::dicho(format!(
            "{}, {ocupa}, {}, {explica}",
            o.nombre,
            undaload_idioma::frase(encaje.frase())
        )))
        .w_full()
        .px(10.0)
        .py(7.0)
        .gap(10.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .on_press(move |s: &mut State| {
            if let Some(a) = &mut s.explorar.ficha {
                a.opcion = Some(i);
            }
        })
        .child(
            col()
                .min_w(0.0)
                .grow(1.0)
                .gap(1.0)
                .child(
                    text(o.nombre.clone())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(
                    text(explica)
                        .font(l.k.ty.text_small)
                        .color(if o.recomendada {
                            l.tk.tinta[1]
                        } else {
                            l.tk.tinta[2]
                        })
                        .wrap(),
                ),
        )
        .child(
            col()
                .items_end()
                .gap(1.0)
                .child(text(ocupa).font(l.k.ty.ui).color(l.tk.tinta[1]))
                .children((!palabra.is_empty()).then(|| {
                    row()
                        .gap(4.0)
                        .items_center()
                        .children(icono.map(|x| rune::icon(x, 12.0).color(color)))
                        .child(dato(l, palabra))
                })),
        );
    if puesta {
        fila.fill(l.tk.fill[1]).border(1.0, l.tk.accent)
    } else {
        fila.hover_fill(l.tk.fill[0])
    }
}

fn disparadores(l: &Lienzo, version: &Version) -> Option<El> {
    // Algunos las escriben todas en una, con comas.
    let mut palabras: Vec<&str> = Vec::new();
    for p in version.disparadores.iter().flat_map(|p| p.split(',')) {
        let p = p.trim();
        if !p.is_empty() && !palabras.contains(&p) {
            palabras.push(p);
        }
    }
    if palabras.is_empty() {
        return None;
    }
    let todas = palabras.join(", ");
    Some(
        con_boton(
            l,
            t!("Palabras que lo activan"),
            Some(boton_de_copiar(
                l,
                t!("Copiar todas"),
                t!("Las palabras"),
                todas,
            )),
            superficie(l)
                .py(12.0)
                .child(row().w_full().gap(6.0).flex_wrap().children(
                    palabras.into_iter().enumerate().map(|(i, p)| {
                        let suya = p.to_owned();
                        el().key(format!("palabra-{i}"))
                            .role("button")
                            .label(crate::idioma::dicho(tf!("Copiar {p}")))
                            .px(8.0)
                            .py(4.0)
                            .max_w_full()
                            .radius(l.tk.r_chip)
                            .fill(l.tk.fill[1])
                            .hover_fill(l.tk.fill[2])
                            .press_scale(0.97)
                            .on_press(move |s: &mut State, tx: &mut Tx| {
                                explorar::copiar(s, t!("La palabra"), suya.clone(), tx);
                            })
                            .child(
                                text(formato::partible(p))
                                    .font(l.k.ty.text_small)
                                    .color(l.tk.tinta[0])
                                    .wrap_anywhere()
                                    .max_lines(2),
                            )
                    }),
                )),
        )
        .key("disparadores"),
    )
}

fn boton_de_copiar(l: &Lienzo, nombre: &str, que: &'static str, texto: String) -> El {
    Button::new(crate::idioma::dicho(nombre))
        .variant(ButtonVariant::Ghost)
        .control_size(rune_kit::ControlSize::Small)
        .on_press(move |s: &mut State, tx: &mut Tx| explorar::copiar(s, que, texto.clone(), tx))
        .build(&l.k)
        .label(crate::idioma::dicho(format!(
            "{nombre}: {}",
            formato::minuscula(que)
        )))
        .key(format!("copiar-{que}"))
}

/// Con qué se hizo el ejemplo que se ve.
fn como_se_hizo(l: &Lienzo, r: &Receta) -> El {
    let ajustes = r.ajustes.iter().map(|(nombre, valor)| {
        // «4.5» llega siempre con punto. Lo que no es un número se queda como está.
        let decimal = valor.contains('.') && valor.parse::<f64>().is_ok();
        let valor = if decimal {
            undaload_idioma::con_su_coma(valor)
        } else {
            valor.clone()
        };
        col().min_w(76.0).gap(1.0).child(dato(l, *nombre)).child(
            text(valor)
                .font(l.k.ty.text_small_medium)
                .color(l.tk.tinta[0])
                .truncate(),
        )
    });
    let evitar = r.evitar.as_ref().map(|e| {
        col()
            .w_full()
            .gap(2.0)
            .child(dato(l, t!("Lo que se le pidió evitar")))
            .child(
                text(e.clone())
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .wrap_anywhere()
                    .max_lines(3)
                    .selectable(true),
            )
    });
    let dentro = superficie(l)
        .py(12.0)
        .gap(8.0)
        .child(
            text(r.peticion.clone())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .wrap_anywhere()
                .max_lines(6)
                .selectable(true),
        )
        .children(evitar)
        .children(
            (!r.ajustes.is_empty()).then(|| row().w_full().gap(14.0).flex_wrap().children(ajustes)),
        );
    con_boton(
        l,
        t!("Cómo se hizo este ejemplo"),
        Some(boton_de_copiar(
            l,
            t!("Copiar"),
            t!("La receta"),
            r.para_copiar(),
        )),
        dentro,
    )
    .key("como-se-hizo")
}

/// Lo nuevo de la versión que se mira y lo que cuenta su autor, con su formato.
fn que_cuenta(s: &State, l: &Lienzo, a: &Abierta, version: &Version, clave: &str) -> Vec<El> {
    let de_la_version = explorar::novedades_de(version);
    [
        (t!("De esta versión"), de_la_version.as_str()),
        (t!("Lo que cuenta su autor"), explorar::DESCRIPCION),
    ]
    .into_iter()
    .filter_map(|(titulo, cual)| {
        let suyo = a.leidos.get(cual)?;
        let leido = crate::escrito::el_que_se_ve(s, clave, cual, suyo);
        Some(super::escrito::bloque(
            l,
            cual,
            titulo,
            leido,
            a.entera,
            |s: &mut State| {
                if let Some(a) = &mut s.explorar.ficha {
                    a.entera = !a.entera;
                }
            },
        ))
    })
    .collect()
}

/// Con qué licencia, y qué deja hacer. Si no consta, se dice una vez.
fn permisos(l: &Lienzo, t: &Tarjeta) -> El {
    let caja = superficie(l).py(12.0).gap(6.0);
    let suyo = |caja: El| titulado(l, t!("Licencia"), caja).key("permisos");
    if t.licencia.nombre.is_empty() {
        return suyo(caja.child(parrafo(
            l,
            t!("Su autor no dice con qué licencia lo publica: sin eso, no se puede dar por hecho que deje usarlo."),
            1,
        )));
    }
    let frases = t.licencia.permite.iter().map(|frase| {
        row()
            .w_full()
            .gap(8.0)
            .items_start()
            .child(text("·").font(l.k.ty.ui).color(l.tk.tinta[2]))
            .child(parrafo(l, frase, 1).min_w(0.0).grow(1.0))
    });
    suyo(
        caja.child(
            text(t.licencia.nombre.clone())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap_anywhere(),
        )
        .children(frases)
        .children(t.licencia.texto.clone().map(|url| {
            row().child(
                Button::new(t!("Leerla entera"))
                    .variant(ButtonVariant::Ghost)
                    .control_size(rune_kit::ControlSize::Small)
                    .icon(&icons::ABRIR)
                    .on_press(abrir_web(url))
                    .build(&l.k)
                    .label(t!("Leer la licencia entera en su web"))
                    .key("leer-licencia"),
            )
        })),
    )
}

fn mas_datos(l: &Lienzo, a: &Abierta, version: &Version) -> El {
    let t = &a.tarjeta;
    let mut datos: Vec<(&str, String)> = Vec::new();
    if let Some(base) = version.base.as_ref().or(t.base.as_ref()) {
        let que = if t.clase.es_complemento() {
            t!("Funciona con")
        } else {
            t!("Sale de")
        };
        datos.push((que, base.clone()));
    }
    datos.extend(t.millones.map(|m| (t!("Parámetros"), parametros(m))));
    datos.extend(
        version
            .fecha
            .map(|f| (t!("Publicado"), formato::fecha_publicada(f))),
    );
    if t.bajadas > 0 {
        datos.push((
            t!("Se ha descargado"),
            tf!("{} veces", formato::cantidad(t.bajadas)),
        ));
    }
    if let Some(o) = a.elegida().filter(|o| o.archivos.len() > 1) {
        datos.push((t!("Son"), tf!("{} archivos", o.archivos.len())));
    }
    let dentro = superficie(l)
        .children(datos.iter().enumerate().flat_map(|(i, (nombre, valor))| {
            let raya = (i > 0).then(|| linea(l));
            raya.into_iter()
                .chain([renglon(l, nombre, valor.clone())])
                .collect::<Vec<_>>()
        }))
        // Si no se puede bajar, ese botón ya está arriba.
        .children(
            version
                .cerrada
                .is_none()
                .then(|| row().py(10.0).child(ver_en_su_web(l, t))),
        );
    titulado(l, t!("Datos"), dentro).key("mas-datos")
}

fn ver_en_su_web(l: &Lienzo, t: &Tarjeta) -> El {
    let nombre = tf!("Ver en {}", t.sitio.nombre());
    super::buscar::boton_web(l, &nombre, t.web.clone(), "ver-modelo-en-su-web")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_parametros_se_escriben_como_en_todas_partes() {
        assert_eq!(parametros(8_030.0), "8B");
        assert_eq!(parametros(1_700.0), "1,7B");
        assert_eq!(parametros(135.0), "135M");
    }

    /// Solo se dice que va por Tor mientras va por él.
    #[test]
    fn de_civitai_en_privado_se_dice_por_donde_va_ahora() {
        let mut s = State::default();
        s.preferencias.privada = true;
        for (via, por_tor, normal) in [
            (Via::Tor, true, false),
            (Via::Avisando, false, true),
            (Via::Normal, false, true),
            (Via::Esperando, false, false),
        ] {
            s.via = via;
            let dicho = por_donde_se_le_pregunta(&s);
            assert_eq!(dicho.contains("se le pregunta por Tor"), por_tor, "{via:?}");
            assert_eq!(dicho.contains("conexión normal"), normal, "{via:?}");
        }
    }

    /// Lo que la plataforma marca para adultos no se trae con el candado echado. Sin él, lo de Civitai se ve, porque ya se
    /// ha pedido al poner su cuenta, y lo de los demás, al destaparlo.
    #[test]
    fn lo_tapado_ni_se_pide() {
        let mut s = State::default();
        let (_, escena) = crate::escenas::ESCENAS
            .iter()
            .find(|(nombre, _)| *nombre == "modelo-tapado")
            .expect("escena");
        escena(&mut s);
        let mira = |s: &State| {
            let a = s.explorar.ficha.as_ref().expect("ficha");
            a.se_ensena(s, a.muestra)
        };
        assert!(!mira(&s));
        s.preferencias.con_candado = false;
        assert!(mira(&s));
        let a = s.explorar.ficha.as_mut().expect("ficha");
        let mut de_otro = (*a.tarjeta).clone();
        de_otro.sitio = Sitio::HuggingFace;
        a.tarjeta = std::sync::Arc::new(de_otro);
        assert!(!mira(&s));
        s.explorar.ficha.as_mut().expect("ficha").destapada = true;
        assert!(mira(&s));
        s.preferencias.con_candado = true;
        assert!(!mira(&s));
    }
}
