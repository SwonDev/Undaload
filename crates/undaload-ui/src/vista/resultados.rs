//! La lista de resultados: una fila por obra, que se abre para ver sus copias. La primera línea dice
//! qué es; la segunda, en qué calidad e idioma y de dónde viene.

use std::borrow::Cow;

use crate::idioma::text;
use rune::{
    Align, Anim, Color, Curve, Easing, El, FocusGroupAxis, FocusGroupMove, GrowthSpec, Transition,
    Tx, col, el, row,
};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Skeleton};
use undaload_sources::abierto::Proyecto;
use undaload_sources::category::Category;
use undaload_sources::source::SourceKind;

use super::Lienzo;
use super::filtros;
use super::marea::{Mar, olita};
use super::piezas::{
    ANCHO_LISTA, Desliza, Diana as _, ancho_panel, cuenta, dato, de_alto, letra_grande, margen,
    por_piezas,
};
use crate::agrupar::{self, Linea, Obra};
use crate::consultor;
use crate::criba::{Columna, Por};
use crate::formato;
use crate::icons;
use crate::marcados;
use crate::mas;
use crate::menus::{self, Sobre};
use crate::obra;
use crate::programas::{self, visto::Toca};
use crate::runtime;
use crate::seguimiento;
use crate::state::{Orden, Resultado, State};
use crate::vista::piezas::Dice as _;

/// Ancho de ventana a partir del cual caben la lista y la ficha.
pub(super) const DOS_COLUMNAS: f32 = 980.0;
const COMPARTEN: f32 = 120.0;
/// Lo que «Velocidad · Comparten» asoma por delante de su columna, sobre el hueco del nombre, que en la cabecera va vacío.
const ASOMA: f32 = 20.0;
/// La de cuánto gusta un proyecto, si no hay nada que se comparta: una estrella y su cifra.
const ESTRELLAS: f32 = 84.0;
const TAMANO: f32 = 72.0;
const FECHA: f32 = 92.0;
const COMO: f32 = 150.0;
const FUENTE: f32 = 128.0;
/// Lo menos que se le deja al nombre para dar a la calidad y a la fuente una columna suya.
const NOMBRE: f32 = 300.0;
/// El hueco entre dos columnas.
const ENTRE: f32 = 10.0;
/// Lo que la señal de cuánto se comparte le deja al texto de su izquierda, donde no hay columnas.
const CEDE: f32 = 9.0;
/// Cuántas versiones hay, en cifra y con su punta. Con la palabra se llevaba el sitio del nombre en todas las filas, y
/// casi ninguna tiene varias.
const COPIAS: f32 = 56.0;
const ACCION: f32 = 32.0;
/// Lo que miden las letras del botón de un programa. Con columnas salen del hueco de la luna, que en un programa va siempre
/// vacío; sin ellas, de la segunda línea.
const LETRAS: f32 = 2.0 * ACCION + ENTRE;
const SEGUIR: f32 = 88.0;
/// Lo que se sangra una copia bajo su obra.
const SANGRIA: f32 = 24.0;

/// Qué columnas se ven: las que caben y tienen algo que decir. Las que no, se quitan enteras y lo suyo pasa a la segunda
/// línea.
#[derive(Clone, Copy)]
struct Columnas {
    /// Calidad e idioma.
    como: bool,
    fuente: bool,
    comparten: bool,
    /// Lo que mide la de cuánta gente.
    ancho_gente: f32,
    tamano: bool,
    fecha: bool,
    /// Caben las frases enteras en la segunda línea.
    holgada: bool,
    /// Caben las cifras en columnas, las tengan o no.
    con_cifras: bool,
    /// Caben los botones que acompañan al de bajar.
    con_botones: bool,
    /// Va en el apartado de su fuente, que ya la nombra.
    en_su_fuente: bool,
    /// Lo que mide la del botón de bajar en esta fila.
    accion: f32,
}

/// De qué hay datos bastantes para darles una columna.
#[derive(Clone, Copy)]
struct ConDatos {
    /// Calidad o idioma.
    como: bool,
    gente: bool,
    tamano: bool,
    fecha: bool,
}

impl ConDatos {
    /// Una columna casi vacía le quita al nombre un sitio que necesita: tiene que usarla al menos una de cada tres
    /// filas. Hasta que contestan todas no se sabe, y una columna que entra y sale marea.
    fn de(s: &State) -> Self {
        let todas = s.resultados.len();
        if todas == 0 || s.busqueda.as_ref().is_some_and(|b| b.pendientes() > 0) {
            return Self {
                como: true,
                gente: true,
                tamano: true,
                fecha: true,
            };
        }
        let bastan = |que: fn(&Resultado) -> bool| {
            let hacen_falta = todas.div_ceil(3);
            s.resultados
                .iter()
                .filter(|r| que(r))
                .take(hacen_falta)
                .count()
                == hacen_falta
        };
        Self {
            como: bastan(dice_como_viene),
            gente: bastan(dice_cuanta_gente),
            tamano: bastan(|r| r.hit.size.is_some()),
            fecha: bastan(|r| r.hit.added.is_some()),
        }
    }
}

/// ¿Dice su calidad o su idioma? Lo mismo que enseña su columna, sin componerlo: se pregunta de todas al pintar.
fn dice_como_viene(r: &Resultado) -> bool {
    use undaload_sources::idioma::Idioma;
    let en_su_pagina = r.hit.video.is_some()
        && r.hit
            .quality
            .as_ref()
            .is_some_and(|q| q.resolution.is_some());
    en_su_pagina
        || r.ficha.calidad.is_some()
        || r.ficha.varios_idiomas
        || r.hit.idioma != Idioma::NoDice
}

/// ¿Dice cuánta gente lo comparte, o a cuánta le gusta?
fn dice_cuanta_gente(r: &Resultado) -> bool {
    match &r.proyecto {
        Some(p) => {
            !matches!(p.forja, SourceKind::Homebrew | SourceKind::HomebrewCasks) && !r.es_rehecho()
        }
        // eD2k dice al menos que lo tiene la red.
        None => r.hit.seeders.is_some() || r.hit.source == SourceKind::Ed2k,
    }
}

/// Lo que mide la columna de cuánta gente: con proyectos nada más, lo que su cifra. Hasta que contestan todas no se sabe.
fn ancho_de_gente(s: &State) -> f32 {
    let falta = s.busqueda.as_ref().is_some_and(|b| b.pendientes() > 0);
    if !falta && !s.resultados.is_empty() && s.resultados.iter().all(|r| r.proyecto.is_some()) {
        ESTRELLAS
    } else {
        COMPARTEN
    }
}

/// Lo que mide el hueco de las copias. Igual con la palabra que sin ella: si no, todas las columnas se correrían.
fn hueco_de_copias(l: &Lienzo) -> f32 {
    l.k.text_size(COPIAS)
}

/// ¿Es del nombre el hueco de cuánta gente? De un proyecto que no lo cuenta, si es la primera columna: no hay otra a su
/// izquierda que se mueva.
fn sin_su_hueco(que: Columnas, r: &Resultado) -> bool {
    que.comparten && !que.como && !que.fuente && r.proyecto.is_some() && !dice_cuanta_gente(r)
}

/// Lo que mide el dibujo de una fila.
fn ancho_del_dibujo(l: &Lienzo) -> f32 {
    if l.compacto { 44.0 } else { 56.0 }
}

/// Lo que le queda al nombre en una fila con esas columnas.
fn ancho_del_nombre(s: &State, l: &Lienzo, que: Columnas) -> f32 {
    let columna = |hay: bool, ancho: f32| {
        if hay {
            l.k.text_size(ancho) + ENTRE
        } else {
            0.0
        }
    };
    let agrupa = titulos_y_resultados(s).is_some() && que.con_botones;
    let ocupan = columna(que.como, COMO)
        + columna(que.fuente, FUENTE)
        + columna(que.comparten, que.ancho_gente)
        + columna(que.tamano, TAMANO)
        + columna(que.fecha, FECHA)
        + if agrupa {
            hueco_de_copias(l) + ENTRE
        } else {
            0.0
        }
        + columna(que.con_botones && hay_series(s), SEGUIR)
        + if que.con_cifras { ACCION + ENTRE } else { 0.0 };
    sitio(s, l).1 - 2.0 * 12.0 - ancho_del_dibujo(l) - ENTRE - ocupan - que.accion - ENTRE
}

/// Lo que se dice en `ancho`, sin dejar ningún dato a medias: el que no cabe entero no se dice. El primero y una frase
/// larga sí se cortan, que algo dicen.
fn los_que_caben(partes: &[String], ancho: f32, mide: impl Fn(&str) -> f32) -> String {
    const FRASE: usize = 30;
    los_que_caben_con(partes, ancho, FRASE, mide)
}

/// `frase`: letras desde las que algo se entiende aunque le falte el final.
fn los_que_caben_con(
    partes: &[String],
    ancho: f32,
    frase: usize,
    mide: impl Fn(&str) -> f32,
) -> String {
    let mut dicho = String::new();
    for parte in partes {
        let con_el = if dicho.is_empty() {
            parte.clone()
        } else {
            format!("{dicho} · {parte}")
        };
        let cabe = mide(&con_el) <= ancho;
        if !cabe && !dicho.is_empty() && parte.chars().count() < frase {
            break;
        }
        dicho = con_el;
        if !cabe {
            break;
        }
    }
    dicho
}

/// Dónde empieza la columna de resultados y cuánto mide. Al abrir la ficha al lado no se mueve:
/// solo se estrecha lo que le falte.
fn sitio(s: &State, l: &Lienzo) -> (f32, f32) {
    let panel = ancho_panel(s, l) - 2.0 * (margen(l) - 12.0);
    let izquierda = ((panel - ANCHO_LISTA) / 2.0).max(0.0);
    let ficha = if s.ficha().is_some() && l.ancho >= DOS_COLUMNAS {
        s.ancho_detalle
    } else {
        0.0
    };
    (izquierda, (panel - ficha - izquierda).min(ANCHO_LISTA))
}

/// El agua de una pantalla sin nada. El mensaje va centrado en lo que deja la franja: por debajo queda ella y la mitad de lo
/// que sobre. Si falta sitio, sale de la franja.
fn bajo_lo_dicho(franja: f32, sobra: f32) -> Mar {
    super::marea::la_que_cabe(franja + if sobra < 0.0 { sobra } else { sobra * 0.5 })
}

/// El agua que cabe al pie cuando los resultados son pocos. Con la ficha al lado, ninguna: pasaría por
/// detrás de sus datos.
pub(super) fn orilla(s: &State, l: &Lienzo) -> Mar {
    /// Lo que va encima del panel y el aire de alrededor de lo que va detrás de la última fila.
    const LO_DEMAS: f32 = 56.0 + 34.0;
    /// La ola, lo que se dice y su botón, cuando los filtros no dejan nada.
    const MENSAJE: f32 = 280.0;
    if s.cribado_del_todo() {
        let franja = super::piezas::franja_del_agua(l);
        let sobra = l.alto - l.flota - LO_DEMAS - l.cristal - franja - l.k.text_size(MENSAJE);
        return bajo_lo_dicho(franja, sobra);
    }
    let quietas = s.busqueda.as_ref().is_some_and(|b| b.pendientes() == 0);
    if quietas && s.resultados.is_empty() && s.ficha().is_none() {
        /// La ola, lo que se dice en dos líneas y un renglón de botones; y cada renglón más.
        const VACIO: f32 = 256.0;
        const RENGLON: f32 = 38.0;
        let de_mas = if l.compacto {
            2.0
        } else if l.panel < 720.0 {
            1.0
        } else {
            0.0
        };
        // Dentro de una categoría, debajo van unos títulos de los que hay.
        let titulos = match s.categoria {
            Some(c) if crate::sin_nada::de_lo_que_hay(c, "").is_empty() => 0.0,
            Some(_) if l.compacto => 3.0,
            Some(_) => 1.4,
            None => 0.0,
        };
        let de_mas = de_mas + titulos;
        let franja = super::piezas::franja_del_agua(l);
        let mensaje = l.k.text_size(VACIO + RENGLON * de_mas);
        let sobra = l.alto - l.flota - LO_DEMAS - l.cristal - franja - mensaje;
        return bajo_lo_dicho(franja, sobra);
    }
    if !quietas || s.lineas.is_empty() || s.ficha().is_some() {
        return Mar::Bajamar;
    }
    let hueco = l.alto - l.flota - LO_DEMAS - l.cristal;
    // Por obra no hay filas que contar ni va nada detrás: se mide lo que hay, con su aire de arriba y de abajo.
    if let Some(alto) = l.por_obra {
        return super::marea::la_mas_alta(hueco - alto - 64.0);
    }
    let filas = s.lineas.len() as f32 * l.fila(52.0);
    // En estrecho, las salidas del final no caben en un renglón: ocupan hasta tres. Y ofrecer otra web, dos.
    let en_estrecho = 2 + usize::from(ninguno_es(s, l).is_some());
    let renglones = detras(s, l).len() + if l.compacto { en_estrecho } else { 0 };
    let detras = renglones as f32 * (l.k.text_size(32.0) + 8.0);
    // Pedir la cuenta ocupa dos renglones donde no cabe en uno.
    let cuenta = super::explorar::falta_al_buscar(s, l).map_or(0.0, |_| l.k.text_size(48.0));
    super::marea::la_mas_alta(hueco - filas - detras - cuenta)
}

/// La cabecera, las filas y lo que va debajo comparten columna.
pub(super) fn en_su_sitio(s: &State, l: &Lienzo, contenido: El) -> El {
    let (izquierda, ancho) = sitio(s, l);
    col()
        .w_full()
        .items_start()
        .pl(izquierda)
        .child(contenido.w(ancho))
}

/// ¿Hay sitio aparte para cuántas copias hay de cada una? Mientras no llega nada también: casi siempre las hay, y si no
/// las columnas se correrían al llegar.
fn puede_traer_copias(s: &State) -> bool {
    titulos_y_resultados(s).is_some() || s.resultados.is_empty()
}

fn columnas_de(s: &State, l: &Lienzo) -> Columnas {
    // Los cortes cuentan el hueco de la lista, con sus márgenes.
    // Con el texto más grande, en el mismo ancho cabe menos.
    let lista = (sitio(s, l).1 + 2.0 * (margen(l) - 12.0)) / l.k.text_scale();
    // Lo que queda para el nombre cuando están la miniatura, las cifras y los botones.
    let botones = if puede_traer_copias(s) {
        COPIAS + ENTRE
    } else {
        0.0
    } + if hay_series(s) { SEGUIR + ENTRE } else { 0.0 }
        + 2.0 * (ACCION + ENTRE);
    let con = ConDatos::de(s);
    let ancho_gente = ancho_de_gente(s);
    let cifras: f32 = [
        (con.gente, ancho_gente),
        (con.tamano, TAMANO),
        (con.fecha, FECHA),
    ]
    .into_iter()
    .filter(|(hay, _)| *hay)
    .map(|(_, ancho)| ancho + ENTRE)
    .sum();
    let nombre = lista - 2.0 * 12.0 - 56.0 - ENTRE - cifras - botones;
    // De un juego, su segunda línea dice otra cosa: si funciona en este Mac.
    let como = con.como && !buscando_juegos(s) && nombre - COMO - ENTRE >= NOMBRE;
    let nombre = nombre - if como { COMO + ENTRE } else { 0.0 };
    Columnas {
        como,
        fuente: nombre - FUENTE - ENTRE >= NOMBRE,
        comparten: lista >= 460.0 && con.gente,
        ancho_gente,
        tamano: lista >= 620.0 && con.tamano,
        // Con la ficha abierta la dice ella, y el nombre gana su ancho.
        fecha: lista >= 780.0 && s.ficha().is_none() && con.fecha,
        holgada: lista >= 1_000.0,
        con_cifras: lista >= 620.0,
        con_botones: lista >= 460.0,
        en_su_fuente: false,
        accion: ACCION,
    }
}

/// Las de una fila suelta en un sitio de `ancho`: caben las que dejen leer el nombre, primero las que más ayudan a
/// elegir. Con las del panel, en la columna de la conversación el nombre se quedaba en una letra.
fn columnas_sueltas(l: &Lienzo, ancho: f32) -> Columnas {
    /// Lo menos que se le deja al nombre.
    const NOMBRE_SUELTO: f32 = 240.0;
    let lista = ancho / l.k.text_scale();
    let mut nombre = lista - 2.0 * 12.0 - 56.0 - ACCION - ENTRE;
    let mut cabe = |columna: f32| {
        let queda = nombre - columna - ENTRE;
        let si = !l.compacto && queda >= NOMBRE_SUELTO;
        if si {
            nombre = queda;
        }
        si
    };
    let (tamano, comparten) = (cabe(TAMANO), cabe(COMPARTEN));
    let (como, fuente) = (cabe(COMO), cabe(FUENTE));
    Columnas {
        como,
        fuente,
        comparten,
        ancho_gente: COMPARTEN,
        tamano,
        fecha: cabe(FECHA),
        holgada: lista >= 1_000.0,
        con_cifras: tamano,
        con_botones: comparten,
        en_su_fuente: false,
        accion: ACCION,
    }
}

/// Hay episodios: la columna de seguir es de todas las filas.
fn hay_series(s: &State) -> bool {
    s.resultados
        .iter()
        .any(|r| crate::cobertura::serie_para_seguir(s, r).is_some())
}

/// Los nombres de las columnas, que también ordenan, y al lado los órdenes que no tienen la suya.
pub(super) fn orden(s: &State, l: &Lienzo, por_obra: bool) -> El {
    let vistas = como_se_ve(s, l, por_obra);
    if por_obra {
        return row()
            .w_full()
            .pb(4.0)
            .pr(12.0)
            .items_center()
            .justify_between()
            .child(vistas.unwrap_or_else(el))
            .child(filtros::boton(s, l));
    }
    if let Some(vistas) = vistas {
        return col()
            .w_full()
            .child(vistas.pb(4.0))
            .child(orden_de_la_lista(s, l));
    }
    orden_de_la_lista(s, l)
}

/// «Por obra» o «En lista»: lo mismo, de dos maneras. Se recuerda la elegida. Sin nada que ordenar por obra, no hay entre
/// qué elegir.
fn como_se_ve(s: &State, l: &Lienzo, por_obra: bool) -> Option<El> {
    if !por_obra && !s.entera.as_ref().is_some_and(|o| o.sirve()) {
        return None;
    }
    let boton =
        |nombre: &'static str, icono: &'static rune::Icon, clave: &'static str, suya: bool| {
            let elegida = por_obra == suya;
            let ficha = row()
                .key(clave)
                .role("radio")
                .label(crate::idioma::dicho(nombre))
                .checked(elegida)
                .focusable(true)
                .focus_ring(2.0, 0.0, l.tk.accent)
                .h(l.k.text_size(26.0))
                .px(10.0)
                .gap(6.0)
                .items_center()
                .radius(l.tk.r_ctl)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    runtime::preferir(s, |p| p.por_obra = suya);
                    tx.instant();
                })
                .child(rune::icon(icono, 14.0).color(l.tk.tinta[if elegida { 0 } else { 2 }]))
                .child(
                    text(nombre)
                        .font(l.k.ty.text_small_medium)
                        .color(l.tk.tinta[if elegida { 0 } else { 2 }]),
                );
            if elegida {
                ficha.fill(l.tk.fill[1])
            } else {
                ficha.hover_fill(l.tk.fill[0])
            }
        };
    let vistas = row()
        .key("como-se-ve")
        .role("radiogroup")
        .label(t!("Cómo se ve lo encontrado"))
        .px(12.0)
        .gap(2.0)
        .child(boton(
            t!("Por obra"),
            &icons::COLECCION,
            "ver-por-obra",
            true,
        ))
        .child(boton(t!("En lista"), &icons::LISTA, "ver-en-lista", false));
    Some(vistas)
}

/// Al abrir y cerrar la ficha unas columnas salen y otras entran: cambian todas a la vez. Deslizándose cada una a
/// su aire, las cifras pasarían por encima de lo que entra.
fn de_golpe(columna: El) -> El {
    columna
        .transition(Transition::none())
        .frame_motion(Anim::INSTANT)
}

fn orden_de_la_lista(s: &State, l: &Lienzo) -> El {
    let que = columnas_de(s, l);
    let gente = filtros::nombre_de_columna(s, Columna::Gente);
    // Sin sitio para las cabeceras no hay ninguna, aunque su columna quepa.
    let falta = |columna: bool| !(columna && que.con_cifras);
    let sueltos = [
        (
            falta(que.como) && ConDatos::de(s).como && !buscando_juegos(s),
            t!("Calidad"),
            Orden::Calidad,
        ),
        (falta(que.fuente), t!("Fuente"), Orden::Fuente),
        (falta(que.comparten), gente, Orden::Compartidos),
        (falta(que.tamano), t!("Tamaño"), Orden::Tamano),
        (falta(que.fecha), t!("Fecha"), Orden::Recientes),
    ];
    let sueltos: Vec<(&'static str, Orden)> = sueltos
        .into_iter()
        .filter(|(suelto, ..)| *suelto)
        .map(|(_, nombre, orden)| (nombre, orden))
        .collect();
    let cabeza = row().w_full().px(12.0).pb(4.0).gap(ENTRE).items_center();
    if !que.con_cifras {
        let izquierda = row()
            .key("columnas")
            .role("group")
            .label(t!("Orden"))
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .items_center()
            .deslizar_de_lado()
            .child(
                text(t!("Ordenar"; "una lista"))
                    .key("ordenar")
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[2])
                    .shrink_by(0.0)
                    .pr(6.0),
            )
            .child(orden_suelto(s, l, t!("Recomendados"), Orden::Mejores))
            .children(
                sueltos
                    .into_iter()
                    .map(|(nombre, orden)| de_golpe(orden_suelto(s, l, nombre, orden))),
            );
        return cabeza
            .child(de_golpe(izquierda))
            .child(de_golpe(filtros::boton(s, l)));
    }
    // Las cabeceras son de sus columnas; lo que no tiene ninguna va en un solo botón, y no en otra hilera de palabras
    // que parecen lo mismo.
    let cabeza = cabeza.child(de_golpe(
        row()
            .key("columnas")
            .role("group")
            .label(t!("Orden"))
            .grow(1.0)
            .min_w(0.0)
            .gap(4.0)
            .items_center()
            .child(orden_sin_columna(s, l, sueltos, !que.como))
            // Lo que no tiene columna solo se filtra aquí.
            .children(falta_alguna(que).then(|| filtros::boton(s, l))),
    ));
    // De aquí en adelante, lo mismo que mide cada fila: cada nombre cae encima de su columna.
    let nombre = |que: bool, columna: Columna, ancho: f32, lado: Align| {
        que.then(|| de_golpe(ordena(s, l, columna, l.k.text_size(ancho), lado)))
    };
    // Con clave y de golpe, como los nombres: si no, al recoger el lateral «Esta noche» se quedaba atrás, encima de ellos, y
    // se veía dos veces.
    let hueco = |clave: &'static str, ancho: f32| de_golpe(el().w(ancho)).key(clave);
    // Su nombre es más ancho que ella: ocupa parte del hueco de al lado, que no lleva ninguno.
    let series = hay_series(s);
    let se_deja_alguna = (series || titulos_y_resultados(s).is_some())
        && s.resultados.iter().any(crate::noche::se_ofrece);
    let noche = if se_deja_alguna {
        l.k.text_size(40.0)
    } else {
        0.0
    };
    // El hueco es el que tenga justo delante: el de seguir una serie o el de las copias.
    let (de_seguir, de_copias) = if series { (noche, 0.0) } else { (0.0, noche) };
    cabeza
        .children(nombre(que.como, Columna::Calidad, COMO, Align::Start))
        .children(nombre(que.fuente, Columna::Fuente, FUENTE, Align::Start))
        .children(nombre(
            que.comparten,
            Columna::Gente,
            que.ancho_gente,
            Align::End,
        ))
        .children(nombre(que.tamano, Columna::Tamano, TAMANO, Align::End))
        .children(nombre(que.fecha, Columna::Fecha, FECHA, Align::End))
        .children(
            titulos_y_resultados(s)
                .map(|_| hueco("sobre-las-copias", hueco_de_copias(l) - de_copias)),
        )
        .children(series.then(|| hueco("sobre-seguir", l.k.text_size(SEGUIR) - de_seguir)))
        // Lo que hace la luna, dicho una vez encima de todas.
        .child(
            hueco("sobre-la-luna", ACCION + noche).children(se_deja_alguna.then(|| {
                de_golpe(text(t!("Esta noche")))
                    .key("columna-noche")
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[2])
                    .align(Align::End)
                    .w(ACCION + noche)
            })),
        )
        .child(hueco("sobre-bajar", ACCION))
}

/// ¿Está a la vista la cabecera de esa columna, con su punta?
pub(super) fn se_ve_la_columna(s: &State, l: &Lienzo, c: Columna) -> bool {
    let que = columnas_de(s, l);
    que.con_cifras
        && !super::buscar::se_ve_por_obra(s)
        && match c {
            Columna::Calidad => que.como,
            Columna::Fuente => que.fuente,
            Columna::Gente => que.comparten,
            Columna::Tamano => que.tamano,
            Columna::Fecha => que.fecha,
        }
}

/// Con columnas, «Filtrar» va detrás del orden; sin ellas y por obra, al final de la línea.
pub(super) fn filtrar_a_la_izquierda(s: &State, l: &Lienzo) -> bool {
    columnas_de(s, l).con_cifras && !super::buscar::se_ve_por_obra(s)
}

/// ¿Hay algo por lo que se filtra que no tenga su columna a la vista?
fn falta_alguna(que: Columnas) -> bool {
    !(que.como && que.fuente && que.comparten && que.tamano && que.fecha)
}

/// Hacia dónde ordena el que manda, para quien lo oye.
fn sentido(orden: Orden) -> &'static str {
    match orden {
        Orden::Compartidos | Orden::Tamano => t!(", ahora de mayor a menor"),
        Orden::MenosCompartidos | Orden::TamanoMenor => t!(", ahora de menor a mayor"),
        Orden::Recientes => t!(", ahora lo más nuevo primero"),
        Orden::Antiguos => t!(", ahora lo más antiguo primero"),
        Orden::Calidad => t!(", ahora la mejor primero"),
        Orden::PeorCalidad => t!(", ahora la peor primero"),
        Orden::FuentePorNombre => t!(", ahora por su nombre"),
        Orden::Mejores | Orden::Fuente => "",
    }
}

/// La flecha del orden que manda. «Recomendados» no tiene del revés.
fn flecha(orden: Orden) -> Option<&'static rune::Icon> {
    (orden != Orden::Mejores).then_some(if orden.derecho() == orden {
        &icons::ORDEN_BAJA
    } else {
        &icons::ORDEN_SUBE
    })
}

/// «Recomendados ⌄»: cómo está ordenado y, dentro, los órdenes que no tienen columna y «Con licencia». Elegir el que ya
/// manda le da la vuelta. Si manda una columna, dice «Ordenar»: cuál es ya lo dice ella.
fn orden_sin_columna(
    s: &State,
    l: &Lienzo,
    sueltos: Vec<(&'static str, Orden)>,
    calidad_dentro: bool,
) -> El {
    const ANCLA: &str = "columna-orden";
    let todos: Vec<(&'static str, Orden)> = std::iter::once((t!("Recomendados"), Orden::Mejores))
        .chain(sueltos)
        .collect();
    let puesto = todos.iter().find(|(_, o)| filtros::ordena_por(s, *o));
    let puesto = puesto.map(|(n, _)| *n);
    let dicho = puesto.map_or_else(
        || t!("Ordenar"; "una lista").to_owned(),
        |n| tf!("Ordenado por {}", n.to_lowercase()) + sentido(s.orden),
    );
    // De dónde salen la calidad y el idioma lo cuenta su columna; sin ella, este botón.
    let segun = obra::segun_quien(s.resultados.iter()).filter(|_| calidad_dentro);
    let dicho = segun.map_or_else(|| dicho.clone(), |segun| format!("{dicho}. {segun}"));
    let boton = Button::new(crate::idioma::dicho(
        puesto.unwrap_or(t!("Ordenar"; "una lista")),
    ));
    match puesto.and_then(|_| flecha(s.orden)) {
        Some(flecha) => boton.icon(flecha),
        None => boton,
    }
    .trailing_with(punta(false))
    .variant(ButtonVariant::Ghost)
    .control_size(rune_kit::ControlSize::Small)
    .on_press(move |s: &mut State, tx: &mut Tx| {
        let ordenes = todos.iter().enumerate().map(|(i, (nombre, orden))| {
            let puesto = filtros::ordena_por(s, *orden);
            menus::Linea::nueva(format!("orden:{i}"), *nombre).marcada(puesto)
        });
        let permiso = menus::Linea::nueva("con-licencia", t!("Con licencia"));
        let hoja = menus::Hoja::con_grupos(vec![
            ordenes.collect(),
            vec![permiso.marcada(s.criba().is_some_and(|c| c.con_licencia))],
        ]);
        let todos = todos.clone();
        menus::abrir_hoja(s, hoja, ANCLA, tx, move |s: &mut State, elegido, tx| {
            if elegido == "con-licencia" {
                s.cribar(Por::Licencia, |c| c.con_licencia = !c.con_licencia);
                tx.instant();
                return;
            }
            let i = elegido.strip_prefix("orden:").and_then(|i| i.parse().ok());
            if let Some((_, orden)) = i.and_then(|i: usize| todos.get(i)) {
                let orden = if filtros::ordena_por(s, *orden) {
                    s.orden.al_reves()
                } else {
                    *orden
                };
                poner_orden(s, orden, tx);
            }
        });
    })
    .build(&l.k)
    // Su letra empieza donde el dibujo de las filas.
    .ml(-12.0)
    .label(crate::idioma::dicho(dicho))
    .key(ANCLA)
}

pub(super) fn poner_orden(s: &mut State, orden: Orden, tx: &mut Tx) {
    s.orden = orden;
    s.soltar_orden();
    // Con todas las filas cambiando de sitio, unas pasarían por encima de otras.
    tx.instant();
    // Quien cambia el orden quiere ver qué va ahora delante.
    tx.scroll_to_instant(LISTA, 0.0, 0.0);
}

/// Una fila por llegar, con la forma y en las columnas de las que llegarán.
pub(super) fn hueso(s: &State, l: &Lienzo, i: usize) -> El {
    /// Lo que suele ocupar un título de su columna.
    const TITULOS: [f32; 5] = [0.62, 0.44, 0.7, 0.52, 0.4];
    let que = columnas_de(s, l);
    let ancho_de = |hay: bool, ancho: f32| if hay { ancho + ENTRE } else { 0.0 };
    let cifras = ancho_de(que.como, COMO)
        + ancho_de(que.fuente, FUENTE)
        + ancho_de(que.comparten, que.ancho_gente)
        + ancho_de(que.tamano, TAMANO)
        + ancho_de(que.fecha, FECHA);
    let [dibujo, alto_del_dibujo] = if l.compacto {
        [44.0, 36.0]
    } else {
        [56.0, 40.0]
    };
    let copias = if que.con_cifras { COPIAS + ENTRE } else { 0.0 };
    let botones = if que.con_cifras { 2.0 } else { 1.0 } * (ACCION + ENTRE) + copias;
    let nombre = sitio(s, l).1 - 24.0 - dibujo - ENTRE - l.k.text_size(cifras) - botones;
    let barra = |ancho: f32, alto: f32| Skeleton::new().width(ancho).height(alto).build(&l.k);
    let en_columna = |hay: bool, ancho: f32, suyo: f32, al_final: bool| {
        hay.then(|| {
            let caja = row()
                .w(l.k.text_size(ancho))
                .child(barra(l.k.text_size(suyo), 10.0));
            if al_final { caja.justify_end() } else { caja }
        })
    };
    row()
        .key(format!("por-llegar-{i}"))
        .w_full()
        .h(l.fila(52.0))
        .gap(ENTRE)
        .items_center()
        .child(
            Skeleton::new()
                .width(dibujo)
                .height(alto_del_dibujo)
                .radius(l.tk.r_chip)
                .build(&l.k),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(8.0)
                .child(barra(nombre * TITULOS[i % TITULOS.len()], 12.0))
                .child(barra(nombre * 0.8 * TITULOS[(i + 2) % TITULOS.len()], 9.0)),
        )
        .children(en_columna(que.como, COMO, 96.0, false))
        .children(en_columna(que.fuente, FUENTE, 84.0, false))
        .children(en_columna(
            que.comparten,
            que.ancho_gente,
            que.ancho_gente - 24.0,
            true,
        ))
        .children(en_columna(que.tamano, TAMANO, 48.0, true))
        .children(en_columna(que.fecha, FECHA, 76.0, true))
        .child(el().w(botones - ENTRE))
}

/// Sin sitio para las columnas, los órdenes van en fila, cada uno con su nombre.
fn orden_suelto(s: &State, l: &Lienzo, nombre: &'static str, orden: Orden) -> El {
    let ficha = nombre_que_ordena(s, l, nombre, nombre.to_owned(), orden, false);
    let ficha = super::piezas::anillo_por_dentro(l, ficha)
        // No es la cabecera de una columna: cada fila dice entonces lo que ella diría.
        .key(format!("orden-{nombre}"))
        .shrink_by(0.0)
        .px(8.0);
    if filtros::ordena_por(s, orden) {
        ficha.fill(l.tk.fill[1])
    } else {
        ficha.hover_fill(l.tk.fill[0])
    }
}

/// Un nombre que ordena al pulsarlo y, si ya manda, le da la vuelta. `visto` es lo que se lee, si no es el nombre.
fn nombre_que_ordena(
    s: &State,
    l: &Lienzo,
    nombre: &'static str,
    visto: String,
    orden: Orden,
    al_final: bool,
) -> El {
    let elegida = filtros::ordena_por(s, orden);
    let siguiente = if elegida { s.orden.al_reves() } else { orden };
    let sentido = if elegida { sentido(s.orden) } else { "" };
    let flecha = flecha(s.orden)
        .filter(|_| elegida)
        .map(|flecha| rune::icon(flecha, 12.0).color(l.tk.tinta[0]));
    // De dónde salen la calidad y el idioma se cuenta en su columna, y no en cada fila.
    let segun = (orden == Orden::Calidad)
        .then(|| obra::segun_quien(s.resultados.iter()))
        .flatten();
    let ordenar = tf!("Ordenar por {}{sentido}", nombre.to_lowercase());
    // Lo que se lee va en su nombre: con Control por Voz se pulsa diciéndolo.
    let ordenar = if visto == nombre {
        ordenar
    } else {
        format!("{visto}. {ordenar}")
    };
    let dicho = text(visto)
        .font(if elegida {
            l.k.ty.text_small_medium
        } else {
            l.k.ty.text_small
        })
        .color(if elegida {
            l.tk.tinta[0]
        } else {
            l.tk.tinta[2]
        })
        .truncate();
    let ficha = de_alto(l, row())
        .key(format!("columna-{nombre}"))
        .role("button")
        .label(crate::idioma::dicho(match segun {
            Some(segun) => format!("{ordenar}. {segun}"),
            None => ordenar,
        }))
        .checked(elegida)
        .min_w(0.0)
        .gap(2.0)
        .items_center()
        .radius(l.tk.r_chip)
        .on_press(move |s: &mut State, tx: &mut Tx| poner_orden(s, siguiente, tx));
    let ficha = match segun {
        Some(segun) => ficha.help(crate::idioma::dicho(segun)),
        None => ficha,
    };
    if al_final {
        ficha.children(flecha).child(dicho)
    } else {
        ficha.child(dicho).children(flecha)
    }
}

/// El nombre de una columna. Mide lo que ella, se pega a su lado y lleva la punta que abre su hoja.
fn ordena(s: &State, l: &Lienzo, columna: Columna, ancho: f32, lado: Align) -> El {
    let al_final = matches!(lado, Align::End);
    let nombre = filtros::nombre_de_columna(s, columna);
    // Debajo van las dos cosas: lo rápido que baja y cuántos la comparten.
    let visto = if columna == Columna::Gente && s.resultados.iter().all(|r| r.proyecto.is_none()) {
        format!("{} · {}", t!("Velocidad"), t!("Comparten"))
    } else {
        nombre.to_owned()
    };
    let asoma = if visto == nombre {
        0.0
    } else {
        l.k.text_size(ASOMA)
    };
    let ficha = nombre_que_ordena(s, l, nombre, visto, columna.orden(), al_final);
    let cabecera = row()
        .key(format!("cabecera-{}", columna.ancla()))
        .w(ancho + asoma)
        .ml(-asoma)
        .items_center()
        // También con el botón derecho en cualquier punto de ella.
        .on_secondary_press(move |s: &mut State, _, _: &mut Tx| {
            s.abrir_filtros(Some(columna));
        })
        .child(ficha.shrink());
    let punta = filtros::punta(s, l, columna);
    if al_final {
        // La punta no ocupa y asoma al hueco entre columnas: el nombre acaba donde las cifras.
        cabecera.justify_end().child(punta.mr(filtros::FUERA))
    } else {
        cabecera.child(punta)
    }
}

/// «En español»: esconde lo que no lo dice. Va en la línea de cuántos hay, que se ve a cualquier ancho, y solo si hay
/// de las dos cosas.
pub(super) fn en_espanol(s: &State, l: &Lienzo) -> Option<El> {
    let idioma = s.busqueda.as_ref()?.filtros.idioma.as_deref();
    let puesto = idioma == Some("es");
    (puesto || idioma.is_none() && s.mezcla_idiomas).then(|| {
        filtro(l, t!("En español"), puesto)
            .label(t!("Solo en español: esconde lo que no lo dice"))
            .key("solo-en-espanol")
            .on_press(|s: &mut State, tx: &mut Tx| {
                s.alternar_espanol();
                tx.instant();
                tx.scroll_to_instant(LISTA, 0.0, 0.0);
            })
    })
}

fn filtro(l: &Lienzo, nombre: &'static str, puesto: bool) -> El {
    let ficha = row()
        .role("button")
        .checked(puesto)
        .shrink()
        .h(l.k.text_size(24.0))
        .px(8.0)
        .gap(4.0)
        .items_center()
        .radius(l.tk.r_chip)
        .children(puesto.then(|| rune::icon(&icons::HECHO, 12.0).color(l.tk.accent)))
        .child(
            text(nombre)
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[if puesto { 0 } else { 2 }]),
        );
    if puesto {
        ficha.fill(l.tk.fill[1])
    } else {
        ficha.hover_fill(l.tk.fill[0])
    }
}

/// De dónde salen la calidad y el idioma de estas filas. Se dice una vez, y no en cada una.
pub(super) fn leyenda<'a>(l: &Lienzo, lista: impl Iterator<Item = &'a Resultado>) -> Option<El> {
    obra::segun_quien(lista).map(|segun| dato(l, segun).key("segun-quien"))
}

/// La clave de lo que se desplaza al mirar en lista.
pub(super) const LISTA: &str = "resultados";

/// Lleva el teclado al primero que se ve. Dice si había alguno.
pub(super) fn al_primero(s: &mut State, tx: &mut Tx) -> bool {
    if s.pantalla != crate::state::Pantalla::Buscar {
        return false;
    }
    if super::buscar::se_ve_por_obra(s) {
        let primero = s.entera.as_ref().and_then(|o| super::entera::primero(s, o));
        let Some(clave) = primero else { return false };
        tx.scroll_to_instant(POR_OBRA, 0.0, 0.0);
        tx.focus_when_shown_in(POR_OBRA, clave, true);
        return true;
    }
    // Una cabecera no tiene ficha que abrir.
    let primera = s.lineas.iter().find(|l| matches!(l, Linea::Obra(_)));
    let Some(clave) = primera.map(|&linea| s.clave_de_linea(linea)) else {
        return false;
    };
    s.fila_activa = Some(clave.clone());
    tx.scroll_to_instant(LISTA, 0.0, 0.0);
    tx.focus_when_shown_in(clave, "abrir-ficha", true);
    true
}

/// La clave de lo que se desplaza al mirar por obra.
pub(super) const POR_OBRA: &str = "por-obra";

/// Lo encontrado, por obra, por debajo de la misma cabecera.
pub(super) fn por_obra(s: &State, l: &Lienzo) -> El {
    use super::entera::{self, Donde};
    let (_, ancho) = sitio(s, l);
    let ancho = ancho - 24.0;
    let contenido = match (&s.entera, &s.busqueda) {
        (Some(obra), _) if obra.sirve() => entera::obra(s, l, obra, ancho, Donde::Buscar),
        (_, Some(b)) => entera::esperando(s, l, &b.texto, ancho, Donde::Buscar),
        _ => el(),
    };
    let contenido = quieta_bajo_el_puntero(col().w_full().px(12.0)).child(contenido);
    col()
        .key(POR_OBRA)
        .w_full()
        .h_full()
        .px(margen(l) - 12.0)
        .pt(l.cristal + 24.0)
        .pb(40.0)
        .deslizar(l)
        .child(en_su_sitio(s, l, contenido))
}

/// Mientras el puntero anda por ella, lo que llega no mueve lo que está a punto de pulsarse. Quieto donde estaba no
/// cuenta: la lista ha salido debajo de él, y aún está tomando su orden.
fn quieta_bajo_el_puntero(lista: El) -> El {
    lista
        .on_pointer_move_local(|s: &mut State, _, tx: &mut Tx| {
            if !s.sujetar_lista() {
                tx.live_only();
            }
        })
        .on_hover_change(|s: &mut State, dentro, _: &mut Tx| {
            if !dentro {
                s.soltar_lista();
            }
        })
}

/// Las filas, por debajo de la cabecera de cristal. Para el tabulador son una sola parada, que se
/// recorre con las flechas.
pub(super) fn filas(s: &State, l: &Lienzo) -> El {
    let lienzo = l.clone();
    let alto = l.fila(52.0);
    let abajo = if l.muelle { 20.0 } else { 12.0 };
    let lista = quieta_bajo_el_puntero(col().key("lineas").w_full())
        .growth(GrowthSpec::default())
        // Mientras nadie la mueva, lo mejor que llega entra por arriba a la vista. Una vez movida, no salta.
        .scroll_anchor_off_top()
        .virtual_rows(
            s.lineas.len(),
            alto,
            |s: &State, i| Cow::Owned(s.clave_de_linea(s.lineas[i])),
            move |s: &State, i| linea(s, &lienzo, s.lineas[i], alto),
        )
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Vertical)
        .focus_group_memory(true)
        // De lo que se ve se comprueba cuánta gente lo comparte, y cerca del final se piden más páginas.
        .on_visible_rows(|s: &mut State, lineas: std::ops::Range<usize>| {
            crate::recuento::al_ver(s, lineas.clone()) | mas::al_ver(s, lineas)
        })
        .on_focus_group_move(|s: &mut State, a: FocusGroupMove, _: &mut Tx| {
            // La clave que trae es la del nombre enfocado, igual en todas las filas: vale el puesto.
            s.fila_activa = s.lineas.get(a.index).map(|&linea| s.clave_de_linea(linea));
            // Con las flechas, igual: la fila enfocada no se va a otra parte.
            s.sujetar_lista();
        });
    col()
        .key(LISTA)
        .role("list")
        .label(t!("Resultados"))
        .w_full()
        .h_full()
        .px(margen(l) - 12.0)
        .pt(l.cristal + 10.0)
        .pb(abajo)
        .deslizar(l)
        .child(en_su_sitio(s, l, lista))
        .children(pie(s, l).map(|p| {
            // Va detrás de la última fila: si se abre o se recoge una obra, sale de en medio y vuelve
            // cuando las demás se han apartado. Las páginas que llegan solo lo empujan.
            let abiertas = (s.obras_abiertas.len(), s.plataformas_abiertas);
            // En privado no se ofrece seguirla: cambia igual, sin que nada pase por encima de lo demás.
            let privada = s.preferencias.privada;
            let pie = en_su_sitio(s, l, p).key(format!("pie-{abiertas:?}-{privada}"));
            if s.oceano.quieto.get() {
                return pie.transition(Transition::none());
            }
            pie.transition_motion(Curve::tween(0.16, Easing::EASE_OUT), Anim::INSTANT)
                .enter_delay(0.45)
        }))
}

/// Lo que va detrás de la última fila: que vienen más, lo que se apartó y la ayuda del asistente.
fn pie(s: &State, l: &Lienzo) -> Option<El> {
    let partes = detras(s, l);
    (!partes.is_empty()).then(|| {
        // En la columna del título, que es por donde se viene leyendo.
        let sangria = if l.compacto {
            12.0
        } else {
            12.0 + 56.0 + ENTRE
        };
        col()
            .w_full()
            .pt(12.0)
            .pl(sangria)
            .pr(12.0)
            .gap(8.0)
            .items_start()
            .children(partes)
    })
}

fn detras(s: &State, l: &Lienzo) -> Vec<El> {
    let trae = s.busqueda.as_ref().is_some_and(|b| b.trayendo > 0);
    let vienen = trae.then(|| {
        row()
            .key("vienen-mas")
            .h(l.k.text_size(32.0))
            .gap(8.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Trayendo más")))
    });
    // Buscando ya más a fondo, lo que se ve es por dónde va, y ocupa su línea.
    let en_ello = s.busqueda.as_ref().is_some_and(|b| b.rondas.en_marcha());
    let a_fondo = mas_a_fondo(s, l, ButtonVariant::default());
    let (por_donde_va, a_fondo) = if en_ello {
        (a_fondo, None)
    } else {
        (None, a_fondo)
    };
    // En un renglón, y uno solo con fondo: los otros son para quien no tiene bastante.
    let salidas: Vec<El> = [a_fondo, seguir_esto(s, l), puente(s, l)]
        .into_iter()
        .flatten()
        .collect();
    let salidas = (!salidas.is_empty()).then(|| {
        row()
            .key("si-no-basta")
            .w_full()
            .gap(4.0)
            .items_center()
            .flex_wrap()
            .children(salidas)
    });
    [
        vienen,
        por_donde_va,
        super::explorar::falta_al_buscar(s, l),
        rechazan_a_tor(s, l),
        kad_aparte(s, l),
        salidas,
        ninguno_es(s, l),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Las fuentes que no dejan buscar por Tor, por su nombre, y lo que se puede hacer con cada una.
fn rechazan_a_tor(s: &State, l: &Lienzo) -> Option<El> {
    let cuales = crate::rechaza_tor::rechazan(s);
    (!cuales.is_empty()).then(|| {
        col()
            .key("rechazan-a-tor")
            .w_full()
            .gap(if l.compacto { 12.0 } else { 4.0 })
            .children(cuales.into_iter().map(|kind| {
                let dice = dato(l, tf!("{} no deja buscar por Tor", kind.nombre()));
                let botones = por_otro_lado(l, kind);
                let suya = if l.compacto {
                    // Al lado no caben los dos, y el segundo se quedaba suelto en otro renglón.
                    col()
                        .gap(6.0)
                        .items_start()
                        .child(dice)
                        .child(row().gap(8.0).flex_wrap().children(botones))
                } else {
                    row()
                        .gap(6.0)
                        .items_center()
                        .flex_wrap()
                        .child(dice)
                        .children(botones)
                };
                suya.key(format!("rechaza-{}", kind.id())).w_full()
            }))
    })
}

/// «Otra salida» y «Preguntarle por mi conexión», para esa fuente.
pub(super) fn por_otro_lado(l: &Lienzo, kind: SourceKind) -> [El; 2] {
    // En estrecho van debajo de la frase: con su fondo quedan a ras de ella.
    let como = if l.compacto {
        ButtonVariant::Neutral
    } else {
        ButtonVariant::Ghost
    };
    [
        Button::new(t!("Otra salida"))
            .variant(como)
            .on_press(move |s: &mut State| crate::rechaza_tor::otra_salida(s, kind))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "Preguntar a {} por otra salida de Tor",
                kind.nombre()
            )))
            .key(format!("otra-salida-{}", kind.id())),
        Button::new(t!("Preguntarle por mi conexión"))
            .variant(como)
            .on_press(move |s: &mut State| crate::rechaza_tor::por_mi_conexion(s, kind))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "Preguntar a {} por mi conexión: verá tu dirección",
                kind.nombre()
            )))
            .key(format!("por-mi-conexion-{}", kind.id())),
    ]
}

/// Kad en una búsqueda privada: que por Tor no puede ir, y cómo preguntarle igualmente.
pub(super) fn kad_aparte(s: &State, l: &Lienzo) -> Option<El> {
    use crate::state::KadAparte;
    let siempre = s.preferencias.kad_en_privado;
    let (dice, boton, hacer): (_, _, fn(&mut State)) = match s.busqueda.as_ref()?.kad {
        KadAparte::NoToca => return None,
        KadAparte::Falta => (
            t!("Kad no puede ir por Tor: allí verían tu dirección"),
            t!("Buscar también allí por mi conexión"),
            crate::kad::preguntar,
        ),
        KadAparte::Preguntando => {
            return Some(
                row()
                    .key("kad-aparte")
                    .h(l.k.text_size(32.0))
                    .gap(8.0)
                    .items_center()
                    .child(olita(l))
                    .child(dato(l, t!("Buscando también en Kad, por tu conexión"))),
            );
        }
        KadAparte::Hecho if siempre => (
            t!("También se ha buscado en Kad, por tu conexión"),
            t!("No hacerlo más"),
            |s| crate::kad::recordar(s, false),
        ),
        KadAparte::Hecho => (
            t!("También se ha buscado en Kad, por tu conexión"),
            t!("Hacerlo siempre"),
            |s| crate::kad::recordar(s, true),
        ),
        KadAparte::Fallo => (
            t!("Kad no ha contestado"),
            t!("Volver a preguntar a Kad"),
            crate::kad::preguntar,
        ),
    };
    Some(
        row()
            .key("kad-aparte")
            .w_full()
            .gap(6.0)
            .items_center()
            .flex_wrap()
            .child(dato(l, dice).wrap().max_lines(3))
            .child(
                Button::new(crate::idioma::dicho(boton))
                    .variant(ButtonVariant::Ghost)
                    .on_press(hacer)
                    .build(&l.k)
                    .key("kad-aparte-boton"),
            ),
    )
}

/// Con tan pocos, puede que ninguno sea. No sale hasta que han contestado todas, para no aparecer y desaparecer.
fn ninguno_es(s: &State, l: &Lienzo) -> Option<El> {
    const POCOS: usize = 3;
    let b = s.busqueda.as_ref()?;
    let quietas = b.pendientes() == 0
        && !b.ed2k_pendiente()
        && !b.rondas.en_marcha()
        && b.trayendo == 0
        && b.en_pausa() == 0;
    let pocos = (1..=POCOS).contains(&s.resultados.len()) && !b.criba.puesta();
    (quietas && pocos && !s.preferencias.sin_pistas_de_webs).then(|| {
        row()
            .key("ninguno-es")
            .w_full()
            .gap(6.0)
            .items_center()
            .flex_wrap()
            .child(
                dato(l, t!("¿No es ninguno? Busco otra web que lo tenga"))
                    .wrap()
                    .max_lines(2),
            )
            .child(
                Button::new(t!("Buscar otra web"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(crate::agente::investigar::pedir_lo_buscado)
                    .build(&l.k)
                    .key("ninguno-es-buscar"),
            )
            .child(
                IconButton::new(&icons::QUITAR)
                    .variant(IconButtonVariant::GhostMuted)
                    .label(t!("No volver a decirlo"))
                    .on_press(|s: &mut State| {
                        crate::runtime::preferir(s, |p| p.sin_pistas_de_webs = true);
                    })
                    .build(&l.k)
                    .key("ninguno-es-cerrar"),
            )
    })
}

/// Seguir buscando de otras maneras, o por dónde va.
pub(super) fn mas_a_fondo(s: &State, l: &Lienzo, peso: ButtonVariant) -> Option<El> {
    let b = s.busqueda.as_ref()?;
    if b.rondas.en_marcha() {
        return Some(super::asistente::a_fondo(l, &b.rondas));
    }
    crate::rondas::puede(s).then(|| {
        Button::new(t!("Buscar más a fondo"))
            .icon(&icons::LUPA)
            .variant(peso)
            .on_press(crate::encontrar::mas_a_fondo)
            .build(&l.k)
            .key("buscar-mas-a-fondo")
    })
}

/// Lo que se puede hacer si lo que hay no convence: esperar la película o, de lo demás, enterarse de lo que salga.
pub(super) fn seguir_esto(s: &State, l: &Lienzo) -> Option<El> {
    if let Some((titulo, _)) = crate::quiero::propuesta(s) {
        return Some(
            Button::new(t!("Descárgala sola cuando haya una buena"))
                .icon(&icons::CAMPANA)
                .variant(ButtonVariant::Ghost)
                .on_press(crate::quiero::esperarla)
                .build(&l.k)
                .key("quiero-verla")
                .label(crate::idioma::dicho(tf!(
                    "Descárgala sola cuando haya una buena copia de «{titulo}»"
                ))),
        );
    }
    crate::seguir_webs::por_seguir(s)?;
    let texto = s.busqueda.as_ref().map(|b| b.texto.clone())?;
    Some(
        Button::new(t!("Avísame si sale algo nuevo"))
            .icon(&icons::CAMPANA)
            .variant(ButtonVariant::Ghost)
            .on_press(crate::seguir_webs::seguir_busqueda)
            .build(&l.k)
            .key("seguir-busqueda")
            .label(crate::idioma::dicho(tf!(
                "Avísame si sale algo nuevo de «{texto}»"
            ))),
    )
}

/// Cuando no aparece o cuesta elegir, se puede contar con palabras.
fn puente(s: &State, l: &Lienzo) -> Option<El> {
    let b = s.busqueda.as_ref()?;
    if b.pendientes() > 0 || s.resultados.is_empty() {
        return None;
    }
    let claves = consultor::claves(&b.texto, &b.nombres, b.categoria);
    // Mirar todos los resultados cuesta, y con muchas obras no hace falta.
    (s.grupos.len() > 6 || consultor::con_todo(&s.resultados, &claves) == 0).then(|| {
        Button::new(t!("Cuéntaselo a Undine"))
            .icon(&icons::ASISTENTE)
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| {
                if let Some(texto) = s.busqueda.as_ref().map(|b| b.texto.clone()) {
                    runtime::preguntar_esto(s, &texto);
                }
            })
            .build(&l.k)
            .key("puente-asistente")
    })
}

fn linea(s: &State, l: &Lienzo, linea: Linea, alto: f32) -> El {
    // Hasta que se muevan las flechas, la fila en la que se está es la primera.
    let activa = match &s.fila_activa {
        Some(clave) => *clave == s.clave_de_linea(linea),
        None => primera_con_foco(s) == Some(&linea),
    };
    let fila = match linea {
        Linea::Plataformas(cuantas) => cabecera_plataformas(s, l, cuantas, alto, activa),
        Linea::Parecidas(cuantas) => cabecera_parecidas(s, l, cuantas, alto, activa),
        Linea::Fuente(f, cuantas) => cabecera_de_fuente(s, l, f, cuantas, alto, activa),
        Linea::MasDe(f, faltan) => mas_de_la_fuente(l, f, faltan, alto, activa),
        Linea::MasCopias(_, faltan) => mas_copias(l, faltan, alto, activa),
        Linea::Obra(g) => match s.grupos.get(g) {
            Some(obra) => match s.resultados.get(obra.recomendada) {
                Some(r) => entrada(s, l, r, alto, Papel::Obra(obra), activa),
                None => el().h(alto),
            },
            None => el().h(alto),
        },
        Linea::Copia(g, i) => match (s.grupos.get(g), s.resultados.get(i)) {
            (Some(obra), Some(r)) => entrada(s, l, r, alto, Papel::Copia(obra, i), activa),
            _ => el().h(alto),
        },
    };
    if s.oceano.quieto.get() {
        // Las demás ya están en su sitio: ninguna puede quedarse fundiéndose encima.
        return fila.transition(Transition::none());
    }
    fila
}

/// Cuántos hay y la punta que los abre.
fn cuantos_y_punta(l: &Lienzo, cuantos: usize, abierta: bool) -> El {
    row()
        .gap(6.0)
        .items_center()
        .child(cuenta(l, cuantos))
        .child(punta(abierta)(l.tk.tinta[0]))
}

/// Hacia dónde se abre o se recoge lo que hay debajo.
fn punta(abierta: bool) -> impl FnMut(rune::Color) -> El {
    punta_de(abierta, 14.0)
}

fn punta_de(abierta: bool, lado: f32) -> impl FnMut(rune::Color) -> El {
    move |tinta| {
        let punta = if abierta {
            &icons::PUNTA_ARRIBA
        } else {
            &icons::PUNTA_ABAJO
        };
        rune::icon(punta, lado).color(tinta)
    }
}

/// «En plataformas 24»: abre o pliega lo publicado en ellas.
fn cabecera_plataformas(s: &State, l: &Lienzo, cuantas: usize, alto: f32, activa: bool) -> El {
    let plegadas = s.plataformas_plegadas();
    let dicho = if plegadas {
        tf!("Ver las {cuantas} publicaciones de las plataformas")
    } else {
        tf!("Ocultar las {cuantas} publicaciones de las plataformas")
    };
    row().h(alto).items_center().child(
        Button::new(t!("En plataformas"))
            .trailing(cuantos_y_punta(l, cuantas, !plegadas))
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| s.alternar_plataformas())
            .build(&l.k)
            .key("plataformas")
            .label(crate::idioma::dicho(dicho))
            // Una línea más de la lista: las flechas pasan por ella.
            .focus_group_item(true)
            .tab_index(if activa { 0 } else { -1 }),
    )
}

/// «Internet Archive 24»: de quién es lo que va debajo y cuánto hay. Se pulsa si no se ve todo o para recogerlo.
fn cabecera_de_fuente(
    s: &State,
    l: &Lienzo,
    fuente: SourceKind,
    cuantas: usize,
    alto: f32,
    activa: bool,
) -> El {
    let nombre = fuente.label();
    let n = formato::cantidad(cuantas as u64);
    let titulo = row()
        .key(format!("cabecera-{}", fuente.id()))
        .role("heading")
        .label(crate::idioma::dicho(format!("{nombre} {n}")))
        .h(alto)
        .gap(8.0)
        .items_center();
    if !se_despliega(s, fuente, cuantas) {
        // Lo que deja a cada lado el botón de las que se pliegan: unas y otras empiezan en el mismo sitio.
        return titulo
            .px(14.0)
            .child(
                text(nombre)
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[0])
                    .truncate(),
            )
            .child(cuenta(l, cuantas));
    }
    let desplegada = s.fuentes_desplegadas.contains(&fuente);
    let dicho = if desplegada {
        tf!("Ocultar los {n} de {nombre}")
    } else {
        tf!("Ver los {n} de {nombre}")
    };
    titulo.child(
        Button::new(crate::idioma::dicho(nombre))
            .trailing(cuantos_y_punta(l, cuantas, desplegada))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| s.desplegar_fuente(fuente))
            .build(&l.k)
            .key(format!("fuente-{}", fuente.id()))
            .label(crate::idioma::dicho(dicho))
            // Una línea más de la lista: las flechas pasan por ella.
            .focus_group_item(true)
            .tab_index(if activa { 0 } else { -1 }),
    )
}

/// ¿Se puede plegar y desplegar lo de esa fuente?
fn se_despliega(s: &State, fuente: SourceKind, cuantas: usize) -> bool {
    let cabeceras = s.lineas.iter().filter(|l| matches!(l, Linea::Fuente(..)));
    let unica = cabeceras.take(2).count() == 1;
    agrupar::se_pliega(fuente, cuantas, unica)
}

/// La primera línea a la que llega el tabulador: la cabecera de una fuente que no se pliega no es ningún botón.
fn primera_con_foco(s: &State) -> Option<&Linea> {
    s.lineas.iter().find(|l| match l {
        Linea::Fuente(f, cuantas) => se_despliega(s, *f, *cuantas),
        _ => true,
    })
}

/// «Ver 19 más de Internet Archive», detrás de lo primero suyo.
fn mas_de_la_fuente(l: &Lienzo, fuente: SourceKind, faltan: usize, alto: f32, activa: bool) -> El {
    let n = formato::cantidad(faltan as u64);
    let nombre = fuente.label();
    row().h(alto).items_center().child(
        Button::new(crate::idioma::dicho(tf!("Ver {n} más de {nombre}")))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| s.desplegar_fuente(fuente))
            .build(&l.k)
            .key(format!("mas-de-{}", fuente.id()))
            .focus_group_item(true)
            .tab_index(if activa { 0 } else { -1 }),
    )
}

/// «Ver 19 copias más», detrás de las primeras del primer resultado y a su altura.
fn mas_copias(l: &Lienzo, faltan: usize, alto: f32, activa: bool) -> El {
    let n = formato::cantidad(faltan as u64);
    row().h(alto).pl(SANGRIA).items_center().child(
        Button::new(crate::idioma::dicho(tf!("Ver {n} copias más")))
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| s.ver_todas_las_copias())
            .build(&l.k)
            .key("mas-copias")
            .focus_group_item(true)
            .tab_index(if activa { 0 } else { -1 }),
    )
}

/// «Se parecen poco 62»: lo que solo comparte una palabra con lo buscado o es de otra clase. Va plegado y detrás de
/// todo, con cualquier orden.
fn cabecera_parecidas(s: &State, l: &Lienzo, cuantas: usize, alto: f32, activa: bool) -> El {
    let abiertas = s.busqueda.as_ref().is_some_and(|b| b.con_dudosos);
    let n = formato::cantidad(cuantas as u64);
    let dicho = match (abiertas, cuantas) {
        (false, 1) => t!("Ver el que se parece poco a lo que buscas").to_owned(),
        (false, _) => tf!("Ver los {n} que se parecen poco a lo que buscas"),
        (true, 1) => t!("Ocultar el que se parece poco a lo que buscas").to_owned(),
        (true, _) => tf!("Ocultar los {n} que se parecen poco a lo que buscas"),
    };
    row().h(alto).items_center().child(
        Button::new(t!("Se parecen poco"))
            .trailing(cuantos_y_punta(l, cuantas, abiertas))
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| mas::alternar_dudosos(s))
            .build(&l.k)
            .key("ver-dudosos")
            .label(crate::idioma::dicho(dicho))
            // Una línea más de la lista: las flechas pasan por ella.
            .focus_group_item(true)
            .tab_index(if activa { 0 } else { -1 }),
    )
}

/// Qué es una fila: una obra, una de sus copias o un resultado suelto fuera de la lista.
#[derive(Clone, Copy)]
enum Papel<'a> {
    Obra(&'a Obra),
    Copia(&'a Obra, usize),
    /// Lo que mide su sitio, y si lleva su dibujo delante.
    Suelta(f32, bool),
}

/// Un resultado fuera de la lista: en una respuesta del asistente o entre las novedades. `ancho` es lo que mide el
/// sitio donde va, que no es el panel.
pub fn fila(s: &State, l: &Lienzo, r: &Resultado, alto: f32, ancho: f32, dibujo: bool) -> El {
    entrada(s, l, r, alto, Papel::Suelta(ancho, dibujo), true)
}

/// La segunda línea de una fila, de lo que más ayuda a elegir a lo que menos, que es lo que se corta:
/// calidad, idioma, tamaño, rapidez, si hay copias en castellano, por qué se recomienda y, al final, qué
/// es y de dónde viene.
#[derive(Default)]
struct Segunda {
    /// Que es la recomendada y por qué, en pocas palabras: se lee entero en cualquier ancho.
    recomendada: Option<String>,
    /// Calidad e idioma.
    como: Vec<String>,
    /// El tamaño y la rapidez que no tienen columna: no se cortan nunca.
    cifras: Vec<String>,
    resto: Vec<String>,
    /// No hay sitio ni para la columna del tamaño.
    estrecha: bool,
    /// Y además es un proyecto y su botón va con letras: queda para uno o dos datos y el principio de lo que hace.
    apurada: bool,
    /// Por qué un programa no se instala solo. Va también delante de todo en `como`.
    aviso: Option<&'static str>,
    /// De qué fuente es, si no tiene columna. En estrecho cede su sitio al aviso.
    fuente: Option<&'static str>,
}

/// Lo que ocupa una fila: de una serie de fotos, todas juntas.
fn tamano_de(s: &State, r: &Resultado, obra: Option<&Obra>) -> Option<u64> {
    match obra.filter(|o| o.van_todas()) {
        Some(fotos) => Some(copias_de(s, fotos).filter_map(|c| c.hit.size).sum()),
        None => r.hit.size.or_else(|| lo_que_se_ha_visto(s, r)),
    }
}

/// Lo que ocupa, si su fuente no lo dice y se ha sabido al abrir su ficha.
fn lo_que_se_ha_visto(s: &State, r: &Resultado) -> Option<u64> {
    use crate::state::PreviaTorrent;
    if let Some(p) = &r.proyecto {
        if s.programas.de_paso.sin_abrir(&r.clave()) {
            return None;
        }
        let Some(Some(Ok(Some(version)))) = s.versiones.get(&r.clave()) else {
            return None;
        };
        // De un modelo, con todo lo que baja «Descargar»: sus partes, su pareja y lo que necesita al lado.
        return match programas::de_modelo(s, p, version) {
            Some(elegido) => elegido.opcion.tamano(),
            None => undaload_sources::abierto::para_este_mac(p, version)?.tamano,
        };
    }
    match &s.previa_torrent {
        Some((clave, PreviaTorrent::Lista(t))) if *clave == r.clave() => Some(t.tamano),
        _ => None,
    }
}

fn copias_de<'a>(s: &'a State, obra: &'a Obra) -> impl Iterator<Item = &'a Resultado> {
    obra.copias.iter().filter_map(|&i| s.resultados.get(i))
}

impl Segunda {
    /// `obra`: la que encabeza, con lo que se dice de sus copias. `aviso`: por qué no se instala solo.
    fn de(
        s: &State,
        r: &Resultado,
        que: Columnas,
        obra: Option<&Obra>,
        aviso: Option<&'static str>,
    ) -> Self {
        let de_juegos = r.juego.is_some() || buscando_juegos(s);
        let mut como = if de_juegos {
            super::juegos::segunda_linea(r)
        } else if que.como {
            Vec::new()
        } else {
            obra::como_viene(r)
        };
        // Lo que no es para este Mac no se esconde: se dice para qué es y cómo se usaría aquí.
        let recomendada = obra.and_then(|o| {
            let suya = s.recomendada.as_ref()?;
            (suya.obra == o.clave).then_some(suya)
        });
        // En estrecho, buscando para Android, el sitio es para lo que distingue a cada una.
        let se_sobreentiende = !que.con_cifras
            && s.categoria == Some(undaload_sources::Category::Android)
            && r.hit.category == undaload_sources::Category::Android;
        // La recomendada ya lo dice en su motivo.
        if !de_juegos
            && !se_sobreentiende
            && recomendada.is_none()
            && let Some(dicho) = no_es_de_aqui(r)
        {
            como.insert(0, dicho);
        }
        if r.hit.procedencia.abandonado {
            como.insert(0, t!("Su autor ya no lo mantiene").to_owned());
        }
        if r.hit.procedencia.adulta {
            como.insert(0, t!("Para adultos").to_owned());
        }
        // Delante de todo: es lo primero que hay que saber.
        como.extend(r.aviso.map(|a| consultor::aviso_corto(a).to_owned()));
        como.rotate_right(usize::from(r.aviso.is_some()));
        let mut resto = Vec::new();
        let mut de_que_fuente = None;
        if let Some(p) = &r.proyecto {
            // Lo que hace dice más que su categoría. De un juego, antes si funciona aquí.
            let sitio = if de_juegos { como.len() } else { 0 };
            if !que.fuente && !que.en_su_fuente {
                como.insert(sitio, r.hit.source.nombre().to_owned());
                de_que_fuente = Some(r.hit.source.nombre());
            }
            if p.descripcion.is_empty() {
                resto.push(t!("Código abierto").to_owned());
            } else {
                resto.extend(crate::programas::visto::que_hace(p).map(str::to_owned));
            }
        }
        let mut cifras = Vec::new();
        // En estrecho solo cabe si es para Mac y cuánto ocupa: lo demás va detrás y es lo que se corta.
        if de_juegos && !que.con_botones && como.len() > 1 {
            resto.splice(0..0, como.split_off(1));
        }
        if !que.con_cifras {
            // Sin sitio, de «Muy buena · 1080p» basta lo último.
            for dato in &mut como {
                if let Some((_, corto)) = dato.rsplit_once(" · ") {
                    *dato = corto.to_owned();
                }
            }
        }
        if !que.tamano {
            cifras.extend(tamano_de(s, r, obra).map(formato::tamano));
        }
        if r.proyecto.is_none() && r.aviso.is_none() && !que.comparten {
            cifras.extend(suelta(r).map(str::to_owned));
        }
        // Donde nadie revisa lo que se publica, cuánta gente lo conoce y de cuándo es se ven siempre.
        if let Some(n) = r.hit.procedencia.estrellas {
            cifras.push(if n == 1 {
                t!("1 estrella").to_owned()
            } else {
                let n = formato::cantidad(n);
                tf!("{n} estrellas")
            });
            let fecha = r.hit.added.filter(|_| !que.fecha);
            cifras.extend(fecha.map(formato::fecha_publicada));
        }
        if let Some(video) = &r.hit.video {
            // La duración es lo que distingue un tráiler de la película: no se corta.
            cifras.extend(video.segundos.map(|s| formato::reloj(u64::from(s))));
            resto.extend(video.autor.clone());
        }
        if let Some(obra) = obra {
            let cuantas = agrupar::otras_en_castellano(&s.resultados, obra);
            if cuantas > 0 {
                resto.push(if cuantas == 1 && que.holgada {
                    t!("una en castellano").to_owned()
                } else {
                    tf!("{cuantas} en castellano")
                });
            }
        }
        // Autor y licencia. Lo que publica su autor y no declara ninguna, se dice.
        if !de_juegos {
            let p = crate::procedencia::de(r);
            if r.hit.video.is_none() {
                resto.extend(p.autor);
            }
            let de_su_autor = r.hit.source.lo_publica_su_autor() || r.proyecto.is_some();
            if p.licencia.is_some() || de_su_autor {
                resto.push(
                    p.licencia
                        .as_deref()
                        .map(crate::procedencia::licencia_legible)
                        .unwrap_or_else(|| crate::procedencia::frase(r).to_owned()),
                );
            }
        }
        // Detrás de las cifras: sin sitio se cortan ellos, no el tamaño ni la rapidez.
        resto.extend(obra::extras(r));
        // De un vídeo sin categoría nadie ha dicho qué es: no informa de nada.
        let sin_decir =
            r.hit.video.is_some() && r.hit.category == undaload_sources::Category::Otros;
        // Buscando juegos, que es un juego se sobreentiende.
        if r.proyecto.is_none() && !sin_decir && !de_juegos {
            resto.push(obra::clase(r).to_owned());
        }
        let condiciones = r.condiciones();
        resto.extend(condiciones.map(str::to_owned));
        let apartada = s
            .busqueda
            .as_ref()
            .is_some_and(|b| b.dudosas.contains(&r.clave()));
        let suelto = s.busqueda.as_ref().filter(|_| apartada).and_then(|b| {
            consultor::que_suelto(r, &undaload_sources::rank::palabras_clave(&b.texto))
        });
        if let Some(suelto) = suelto {
            // Delante de todo: es lo primero que hay que saber de esta fila.
            como.insert(
                0,
                match suelto {
                    consultor::Suelto::Trozo => t!("Faltan los demás trozos"),
                    consultor::Suelto::DeDentro => t!("Es una pieza suelta de un programa"),
                }
                .to_owned(),
            );
        }
        let fuente = r.hit.source.nombre();
        let ya_dicha = r.hit.tambien_en.is_empty() && resto.iter().any(|d| d.ends_with(fuente));
        // Que además está en otras sí lo dice, vaya o no en el apartado de una.
        let ya_dicha = ya_dicha || que.en_su_fuente && r.hit.tambien_en.is_empty();
        if r.proyecto.is_none() && !ya_dicha && !que.fuente {
            resto.push(if r.hit.tambien_en.is_empty() {
                fuente.to_owned()
            } else {
                tf!("en {} fuentes", r.hit.tambien_en.len() + 1)
            });
        }
        if r.aviso.is_some() {
            // De lo que no es de fiar importa por qué: si no cabe todo, se corta lo que ocupa y no el aviso.
            resto.splice(0..0, cifras.drain(..));
        }
        como.splice(0..0, aviso.map(str::to_owned));
        Self {
            // Una sola en toda la lista, y delante de todo: lo que se corta es lo demás.
            recomendada: recomendada.map(|x| tf!("Recomendada: {}", x.corto)),
            como,
            cifras,
            resto,
            estrecha: !que.con_cifras,
            // Lo de otras personas no dice qué hace: sus datos se quitan enteros, como siempre.
            apurada: que.accion > ACCION && r.proyecto.is_some(),
            aviso,
            fuente: de_que_fuente,
        }
    }

    fn entera(&self) -> String {
        let recomendada = self.recomendada.as_slice();
        let partes = [recomendada, &self.como, &self.cifras, &self.resto].concat();
        partes.join(" · ")
    }

    /// `ancho` es lo que tiene, si se sabe.
    fn ver(&self, l: &Lienzo, ancho: Option<f32>) -> El {
        if let Some(recomendada) = self.recomendada.as_ref().filter(|_| self.estrecha) {
            // Aquí no cabe todo: lo que ocupa pesa más al decidir que el motivo, que está en la ficha. Que no se instale
            // solo, más aún.
            let aviso = self.aviso.map(str::to_owned);
            return dato(
                l,
                aviso
                    .as_ref()
                    .or(self.cifras.first())
                    .map_or_else(|| recomendada.clone(), |c| tf!("Recomendada · {c}")),
            );
        }
        // Como se va a ver: ya traducido y con sus espacios que no se parten.
        let mide = |t: &str| {
            let visto = formato::juntas(&undaload_idioma::frase(t));
            rune::text::measure(&visto, &[], l.k.ty.text_small, None).0
        };
        if let Some(recomendada) = &self.recomendada {
            // Detrás del motivo, solo lo que quepa entero; de lo que es, que es una frase, se lee el principio.
            let motivo = std::slice::from_ref(recomendada);
            let partes = [motivo, &self.como, &self.cifras, &self.resto].concat();
            return dato(
                l,
                ancho.map_or_else(|| partes.join(" · "), |a| los_que_caben(&partes, a, mide)),
            );
        }
        if let Some(ancho) = ancho.filter(|_| self.apurada) {
            // Repartido entre todos, de lo que hace el programa solo quedaban los puntos suspensivos.
            const FRASE: usize = 20;
            let mut partes = [&self.como[..], &self.cifras, &self.resto].concat();
            if self.aviso.is_some() {
                partes.retain(|p| self.fuente != Some(p.as_str()));
            }
            return dato(l, los_que_caben_con(&partes, ancho, FRASE, mide));
        }
        if self.cifras.is_empty() {
            let partes = [&self.como[..], &self.resto].concat();
            return dato(
                l,
                ancho.map_or_else(|| partes.join(" · "), |a| los_que_caben(&partes, a, mide)),
            );
        }
        if l.compacto && letra_grande(l) {
            // Por columnas solo quedaría el tamaño: en una sola frase, y las cifras delante.
            let partes = [&self.cifras[..], &self.como, &self.resto].concat();
            return dato(l, partes.join(" · ")).truncate();
        }
        if self.estrecha {
            return por_piezas(l, [&self.como[..], &self.cifras, &self.resto].concat());
        }
        // Las cifras miden lo suyo; lo de delante cede si hace falta y lo de detrás se queda con lo
        // que sobre.
        let mut cifras = self.cifras.join(" · ");
        if !self.como.is_empty() {
            cifras.insert_str(0, " · ");
        }
        // Lo que les queda detrás de lo de delante, que no se quita.
        let antes = mide(&self.como.join(" · ")) + mide(&cifras) + mide(" · ");
        let suyo = ancho.map(|a| {
            let caben = los_que_caben(&self.resto, a - antes, mide);
            if mide(&caben) <= a - antes {
                caben
            } else {
                String::new()
            }
        });
        let resto = suyo.unwrap_or_else(|| self.resto.join(" · "));
        let hay_resto = !resto.is_empty();
        let resto = format!(" · {resto}");
        row()
            .w_full()
            .children(
                (!self.como.is_empty())
                    .then(|| dato(l, self.como.join(" · ")).shrink_by(1000.0).min_w(0.0)),
            )
            // Al ajustarse a los puntos de la pantalla puede perder una parte de uno, y ya salía «5 GB…».
            .child(dato(l, cifras.clone()).min_w(mide(&cifras).ceil() + 1.0))
            .children(hay_resto.then(|| dato(l, resto).grow(1.0).flex_basis(0.0).min_w(0.0)))
    }
}

/// La calidad y, debajo, el idioma. La raya dice que ni el nombre ni la página lo cuentan.
fn como_viene(l: &Lienzo, r: &Resultado) -> El {
    let (calidad, idioma) = obra::calidad_e_idioma(r);
    let nada = calidad.is_none() && idioma.is_none();
    col()
        .w(l.k.text_size(COMO))
        .gap(2.0)
        .children(calidad.map(|c| {
            text(c)
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[0])
                .truncate()
        }))
        .children(idioma.map(|i| dato(l, i).truncate()))
        .children(nada.then(|| dato(l, "—").label(t!("Calidad e idioma sin decir"))))
}

/// El nombre de una fuente, que al pulsarlo deja solo lo suyo y, otra vez, lo de todas.
///
/// `de_cual` es la fila en la que está, si está en una: para quien lo oye, el mismo botón en diez filas serían diez iguales.
pub(super) fn solo_de(
    s: &State,
    l: &Lienzo,
    fuente: SourceKind,
    de_cual: Option<&str>,
    nombre: El,
) -> El {
    let solo = s.criba().and_then(|c| c.unica_fuente()) == Some(fuente);
    // Que está puesto lo dice arriba «Solo …»: repetirlo en cada fila solo mancharía.
    row()
        .role("button")
        .label(crate::idioma::dicho(match de_cual {
            Some(fila) => tf!("Ver solo lo de {}, como {fila}", fuente.label()),
            None => tf!("Ver solo lo de {}", fuente.label()),
        }))
        .help(crate::idioma::dicho(if solo {
            t!("Volver a ver todas las fuentes")
        } else {
            t!("Ver solo lo de esta fuente")
        }))
        .checked(solo)
        .max_w_full()
        .min_w(0.0)
        .mx(-6.0)
        .px(6.0)
        .diana()
        .radius(l.tk.r_chip)
        .hover_fill(l.tk.fill[1])
        .press_scale(0.97)
        .on_press(move |s: &mut State| s.solo_de_fuente(fuente))
        .child(nombre)
}

/// Las fuentes que lo dan, por su nombre.
fn en_cuales(r: &Resultado) -> String {
    let todas: Vec<&str> = std::iter::once(r.hit.source)
        .chain(r.hit.tambien_en.iter().copied())
        .map(|f| f.label())
        .collect();
    tf!("Está en {}", formato::enumerar(&todas))
}

/// De dónde sale, y en cuántas más está.
fn de_que_fuente(
    s: &State,
    l: &Lienzo,
    r: &Resultado,
    apartado: Option<SourceKind>,
    fila: &str,
    activa: bool,
) -> El {
    let otras = r.hit.tambien_en.len();
    // Viendo solo unas, la suya es una de esas aunque la copia que se enseña sea de otra.
    let elegida = s.criba().and_then(|c| c.fuente_elegida(r));
    let fuente = elegida
        .or(apartado)
        .filter(|f| r.esta_en(*f))
        .unwrap_or(r.hit.source);
    let nombre = text(fuente.nombre())
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[usize::from(elegida.is_none())])
        .truncate();
    col()
        .w(l.k.text_size(FUENTE))
        .gap(2.0)
        .items_start()
        .child(
            solo_de(s, l, fuente, Some(fila), nombre)
                .key("solo-de-la-fuente")
                // Solo la fila en la que se está entra en el recorrido del tabulador.
                .focus_group_item(false)
                .tab_index(if activa { 0 } else { -1 }),
        )
        .children((otras > 0).then(|| {
            dato(
                l,
                if otras == 1 {
                    t!("y en otra más").to_owned()
                } else {
                    tf!("y en otras {otras}")
                },
            )
            .help(crate::idioma::dicho(en_cuales(r)))
        }))
}

/// Cómo bajará, en una palabra y en escalones; nada si nadie lo dice.
fn rapidez(r: &Resultado) -> Option<(&'static str, f32)> {
    match r.hit.seeders {
        Some(0) => Some(("nadie", 0.0)),
        Some(1..=4) => Some(("lenta", 0.0)),
        Some(5..=49) => Some(("normal", 0.35)),
        Some(_) => Some(("rápida", 1.0)),
        None => None,
    }
}

/// Lo mismo donde no hay columna que diga de qué se habla. Lo corriente se calla: suelto no significa nada.
fn suelta(r: &Resultado) -> Option<&'static str> {
    match rapidez(r)?.0 {
        "nadie" => Some(t!("nadie lo comparte")),
        "lenta" => Some(t!("baja lento")),
        "rápida" => Some(t!("baja rápido")),
        _ => None,
    }
}

fn comparten(s: &State, l: &Lienzo, r: &Resultado, ancho: f32) -> El {
    let hueco = row()
        .w(ancho)
        .h(l.k.text_size(28.0))
        .px(8.0)
        .items_center()
        .justify_end()
        .radius(l.tk.r_chip);
    if let Some(aviso) = r.aviso {
        // Que lo tenga mucha gente no lo hace mejor: es como se reparten los virus.
        return hueco
            .gap(5.0)
            .help(crate::idioma::dicho(consultor::aviso_largo(aviso)))
            .label(t!("No es de fiar"))
            .child(rune::icon(&icons::ALERTA, 14.0).color(l.tk.warn))
            .child(
                text(t!("no es de fiar"))
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.warn),
            );
    }
    let Some((palabra, peso)) = rapidez(r) else {
        // Lo que se baja de un servidor no depende de cuántos lo compartan.
        return match &r.hit.descarga_directa {
            Some(_) => hueco.child(dato(l, t!("directa"))),
            None if r.hit.source == SourceKind::Ed2k => hueco
                .help(t!("La red lo da sin decir cuánta gente lo tiene"))
                .child(dato(l, t!("no se sabe"))),
            None => hueco,
        };
    };
    let gente = r.hit.seeders.filter(|&n| n > 0).map(formato::cantidad);
    let color = match palabra {
        "nadie" => l.tk.bad,
        "lenta" => l.tk.warn,
        _ => l.tk.tinta[0],
    };
    let dicho = match &gente {
        Some(_) => tf!(
            "Descarga {}: lo comparten {}",
            undaload_idioma::texto(palabra),
            r.cuantos(r.hit.seeders.unwrap_or_default())
        ),
        None => t!("No lo comparte nadie").to_owned(),
    };
    let dicho = match r.de_cuando_es_la_cuenta() {
        Some(cuando) => format!("{dicho}. {cuando}"),
        None => dicho,
    };
    // Sin comprobar va apagado y con «~»: se distingue sin añadir un renglón, y al señalarlo se lee por qué.
    let sin_comprobar = r.segun_la_web() && gente.is_some();
    let gente = gente.unwrap_or_default();
    let (gente, tinta) = if sin_comprobar {
        (format!("~{gente}"), l.tk.tinta[2])
    } else {
        (gente, l.tk.tinta[1])
    };
    // De mil en adelante no entra con su «~»: el sitio sale del aire de delante.
    let larga = sin_comprobar && gente.chars().count() > 5;
    let mas = if larga { 10.0 } else { 0.0 };
    let cifras = row()
        .key(format!("gente-{palabra}-{gente}"))
        .gap(4.0)
        .items_center()
        .child(row().w(18.0).justify_center().child(barras(
            l,
            palabra,
            if peso > 0.0 { l.tk.accent } else { color },
        )))
        .child(
            text(undaload_idioma::texto(palabra))
                .font(l.k.ty.ui)
                .color(color)
                .w(l.k.text_size(44.0)),
        )
        .child(
            text(gente)
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(tinta)
                .align(Align::End)
                .w(l.k.text_size(34.0 + mas)),
        );
    hueco
        .pl(if larga { 0.0 } else { 8.0 })
        .help(crate::idioma::dicho(dicho.clone()))
        .label(crate::idioma::dicho(dicho))
        .child(al_cambiar(s, r, cifras))
}

/// La cifra que cambia a la vista lo hace por turnos, como todo lo que releva a otra cosa en su sitio: la de antes se va y
/// entra la de ahora. Al pasar por la lista sale ya puesta.
fn al_cambiar(s: &State, r: &Resultado, cifras: El) -> El {
    let quieto = s.oceano.quieto.get();
    if quieto || crate::recuento::acaba_de_cambiar(s, r) {
        return super::por_turnos(cifras, super::Turno::Releva, quieto);
    }
    cifras
        .transition(Transition::opacity())
        .transition_motion(Anim::INSTANT, Curve::tween(super::SALIR, Easing::EASE_IN))
}

/// Las barras de cuánta gente lo comparte, solas; nada si nadie lo dice.
pub(super) fn salud(l: &Lienzo, r: &Resultado) -> Option<El> {
    let (palabra, peso) = rapidez(r)?;
    let color = match palabra {
        "nadie" => l.tk.bad,
        "lenta" => l.tk.warn,
        _ if peso > 0.0 => l.tk.accent,
        _ => l.tk.tinta[0],
    };
    Some(barras(l, palabra, color))
}

/// El escalón, dibujado: tres barras que se cuentan sin distinguir colores.
fn barras(l: &Lienzo, palabra: &str, color: Color) -> El {
    let llenas = match palabra {
        "rápida" => 3,
        "normal" => 2,
        "lenta" => 1,
        _ => 0,
    };
    row().h(12.0).gap(2.0).items_end().children((0..3).map(|i| {
        el().w(3.0)
            .h(6.0 + 3.0 * i as f32)
            .radius(1.0)
            .fill(if i < llenas { color } else { l.tk.fill[2] })
    }))
}

/// Cuánta gente ha marcado un proyecto.
fn estrellas(l: &Lienzo, p: &Proyecto, ancho: f32) -> El {
    let n = p.estrellas;
    let nombre = if p.forja == SourceKind::HuggingFace {
        t!("me gusta")
    } else {
        t!("estrellas")
    };
    row()
        .w(ancho)
        .h(l.k.text_size(28.0))
        .pr(8.0)
        .gap(4.0)
        .items_center()
        .justify_end()
        .label(crate::idioma::dicho(format!(
            "{} {nombre}",
            formato::cantidad(n)
        )))
        .child(rune::icon(&icons::ESTRELLA, 13.0).color(l.tk.tinta[2]))
        .child(
            text(formato::cantidad(n))
                .font(l.k.ty.ui)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[0]),
        )
}

fn entrada(s: &State, l: &Lienzo, r: &Resultado, alto: f32, papel: Papel, activa: bool) -> El {
    let de_su_apartado = |o: &Obra| Columnas {
        en_su_fuente: o.fuente.is_some(),
        ..columnas_de(s, l)
    };
    let (que, dibujo) = match papel {
        Papel::Suelta(ancho, dibujo) => (columnas_sueltas(l, ancho), dibujo),
        Papel::Obra(obra) => (de_su_apartado(obra), true),
        Papel::Copia(obra, _) => (de_su_apartado(obra), false),
    };
    let que = Columnas {
        // Lo mismo con cualquier palabra: al saberse que se instala no se mueve nada.
        accion: if !que.con_cifras && lo_de_un_programa(s, r, papel).is_some() {
            LETRAS
        } else {
            ACCION
        },
        ..que
    };
    let elegida = match papel {
        Papel::Obra(obra) => s.es_la_fila_de_la_ficha(obra, None),
        Papel::Copia(obra, _) => s.es_la_fila_de_la_ficha(obra, Some(r)),
        Papel::Suelta(..) => s.es_la_ficha(r),
    };
    let copia = matches!(papel, Papel::Copia(..));
    // De una copia importa lo que la distingue: su nombre de origen.
    let fotos = match papel {
        Papel::Obra(obra) if obra.van_todas() => Some(obra),
        _ => None,
    };
    let titulo = if copia {
        obra::de_copia(r)
    } else if let Some(trozos) = fotos.filter(|f| f.son_trozos()) {
        obra::de_trozos(r, trozos.copias.len())
    } else if let Some(fotos) = fotos {
        obra::de_fotos(r, fotos.copias.len())
    } else if matches!(papel, Papel::Suelta(..)) {
        obra::de_tarjeta(s, r)
    } else {
        obra::de_resultado(r)
    };
    // De una obra con más copias, las demás siguen ahí.
    let quitado = match papel {
        Papel::Obra(obra) if obra.copias.len() > 1 => false,
        _ => crate::descarga::ya_no_esta(s, r),
    };
    let no_se_instala = match lo_de_un_programa(s, r, papel) {
        Some(Toca::Descargar | Toca::Web(_)) => programas::visto::que_le_falta(s, r),
        _ => None,
    };
    let datos_con = |que: Columnas| match papel {
        _ if quitado => Segunda {
            resto: vec![t!("Ya no está en su web").to_owned()],
            ..Segunda::default()
        },
        Papel::Obra(obra) => Segunda::de(s, r, que, Some(obra), no_se_instala),
        // Lo demás ya lo dice la fila de la obra, justo encima.
        Papel::Copia(obra, i) if i == obra.recomendada => {
            let recomendada = s.recomendada.as_ref().is_some_and(|x| x.obra == obra.clave);
            let mut resto = vec![
                if recomendada {
                    t!("La recomendada")
                } else {
                    t!("La que se descarga")
                }
                .to_owned(),
            ];
            if !que.como {
                resto.extend(obra::como_viene(r));
            }
            Segunda {
                resto,
                ..Segunda::default()
            }
        }
        Papel::Copia(..) | Papel::Suelta(..) => Segunda::de(s, r, que, None, no_se_instala),
    };
    let datos = datos_con(que);
    // Quien lo oye no ve las columnas: la fila lo dice todo.
    let dicho = datos_con(Columnas {
        como: false,
        fuente: false,
        ..que
    })
    .entera();
    // Por fuentes, lo mismo puede salir en varios apartados: para quien va de oído, cada botón dice en cuál está.
    let en_su_fuente = match papel {
        Papel::Obra(o) | Papel::Copia(o, _) => o.fuente,
        Papel::Suelta(..) => None,
    }
    .map_or_else(String::new, |f| format!(", {}", f.label()));
    // La fila pulsada es también en la que se está para el teclado.
    let clave = match papel {
        Papel::Obra(obra) => Some(agrupar::clave_de_obra(obra)),
        Papel::Copia(obra, _) => Some(agrupar::clave_de_copia(r, obra.fuente)),
        Papel::Suelta(..) => None,
    };
    let abrir = {
        let r = r.clone();
        let fotos = fotos.map(|f| f.clave.clone());
        let suya = clave.clone();
        let apartado = match papel {
            Papel::Obra(o) | Papel::Copia(o, _) => o.fuente,
            Papel::Suelta(..) => None,
        };
        move |s: &mut State, tx: &mut Tx| {
            // Con ⌘ o ⇧ se marca, como en el Finder.
            if let Some(suya) = &suya
                && marcados::al_pulsar(s, suya, tx)
            {
                return;
            }
            match &fotos {
                // De una serie se miran las fotos, no la ficha de una.
                Some(serie) => s.alternar_obra(serie),
                None => {
                    // Con Intro o con dos clics, entera; con uno, al lado de la lista.
                    let a_su_lado = s.es_la_ficha(&r);
                    s.abrir_ficha(&r);
                    s.ficha_en = apartado;
                    if tx.by_keys() || tx.press_clicks() == 2 {
                        s.poner_entera(a_su_lado);
                    }
                }
            }
            if suya.is_some() {
                // Pulsada sin mover antes el puntero, lo que llegara luego la movería de debajo de él.
                s.sujetar_lista();
                s.fila_activa.clone_from(&suya);
            }
        }
    };
    let abre = abrir.clone();
    let marcado = clave.as_deref().is_some_and(|c| s.marcados.tiene(c));
    // Quien lo oye fila a fila no tiene la leyenda delante.
    let de_juegos = r.juego.is_some() || buscando_juegos(s);
    let segun = obra::segun_quien(std::iter::once(r))
        .filter(|_| !de_juegos)
        .map_or_else(String::new, |segun| format!(". {segun}"));
    let nombre = col()
        .key("abrir-ficha")
        .diana()
        .role("button")
        .label(crate::idioma::dicho(format!(
            "{titulo} {dicho}{segun}{en_su_fuente}"
        )))
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .radius(l.tk.r_chip)
        .on_press(abre)
        .child(
            text(titulo.clone())
                .font(if copia { l.k.ty.ui } else { l.k.ty.ui_medium })
                .color(match (quitado, copia) {
                    (true, _) => l.tk.tinta[2],
                    (_, true) => l.tk.tinta[1],
                    _ => l.tk.tinta[0],
                })
                // Al final van la versión, el idioma y la extensión, que es lo que distingue una copia de otra.
                .truncate_middle()
                .help(crate::idioma::dicho(de_que_archivo(r, &titulo))),
        )
        .child(datos.ver(
            l,
            // La que va suelta en una conversación no sabe lo que le queda.
            (!matches!(papel, Papel::Suelta(..))).then(|| {
                let suyo = if sin_su_hueco(que, r) {
                    l.k.text_size(que.ancho_gente) + ENTRE
                } else {
                    0.0
                };
                // Una copia no lleva dibujo, y en su sitio cabe algo más de lo que se dice de ella.
                let sin_dibujo = if dibujo {
                    0.0
                } else {
                    ancho_del_dibujo(l) + ENTRE
                };
                ancho_del_nombre(s, l, que) + suyo + sin_dibujo - if copia { SANGRIA } else { 0.0 }
            }),
        ));
    // La que tiene la ficha abierta.
    let nombre = if elegida {
        nombre.current(rune::Current::True)
    } else {
        nombre
    };
    let mut fila = row()
        .role("listitem")
        .w_full()
        .h(alto)
        .pl(if copia { 12.0 + SANGRIA } else { 12.0 })
        .pr(12.0)
        .gap(10.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .press_fill(l.tk.fill[2])
        .on_press(abrir)
        .focusable(false)
        .label(crate::idioma::dicho(r.hit.title.clone()))
        .children(dibujo.then(|| match &clave {
            Some(clave) if s.marcados.varios() => {
                en_vez_de_su_dibujo(l, alto, marcado, clave.clone())
            }
            _ => super::vistazo::miniatura(s, l, r, alto),
        }))
        .child(nombre);
    if copia {
        // Una raya abarca todas las copias de una obra.
        fila = fila.child(
            el().absolute(12.0 + SANGRIA * 0.5, 0.0)
                .w(1.0)
                .h(alto)
                .key("raya-copias")
                .fill(l.tk.line[2])
                .inert(),
        );
    }
    // Sobre uno de los marcados, el menú es de todos.
    let suyo = if marcado && s.marcados.varios() {
        Sobre::Marcados
    } else {
        Sobre::Resultado(
            Box::new(r.clone()),
            match papel {
                Papel::Obra(obra) => Some(obra.clave.clone()),
                Papel::Copia(..) | Papel::Suelta(..) => None,
            },
        )
    };
    fila = fila.on_secondary_press(menus::al_pulsar(suyo));
    if let (Papel::Copia(..), Some(suya)) = (papel, clave.clone()) {
        fila = fila.on_key(move |s: &mut State, ev, tx| marcados::tecla(s, &suya, ev, tx));
    }
    if let Papel::Obra(obra) = papel {
        fila = fila.on_key({
            let suya = agrupar::clave_de_obra(obra);
            let clave = obra.clave.clone();
            let varias = obra.copias.len() > 1;
            move |s: &mut State, ev, tx: &mut Tx| {
                if marcados::tecla(s, &suya, ev, tx) {
                    return true;
                }
                let abierta = s.obras_abiertas.contains(&clave);
                let pide = matches!(ev.key, rune::Key::Right) && !abierta
                    || matches!(ev.key, rune::Key::Left) && abierta;
                if varias && pide {
                    s.alternar_obra(&clave);
                }
                varias && pide
            }
        });
    }
    if que.como {
        fila = fila.child(de_golpe(como_viene(l, r).key("como")));
    }
    if que.fuente {
        // En el apartado de una fuente, la suya, aunque la copia que se enseña sea de otra.
        let apartado = match papel {
            Papel::Obra(o) | Papel::Copia(o, _) => o.fuente,
            Papel::Suelta(..) => None,
        };
        let proyecto = String::new();
        let de_cual = format!("{}{proyecto}{en_su_fuente}", r.hit.title);
        fila = fila.child(de_golpe(
            de_que_fuente(s, l, r, apartado, &de_cual, activa).key("fuente"),
        ));
    }
    if que.comparten {
        let ancho = l.k.text_size(que.ancho_gente);
        // Homebrew no cuenta a quién le gusta, y el catálogo no apunta cuántas estrellas tienen: un cero sería mentira.
        let celda = match &r.proyecto {
            Some(p) if dice_cuanta_gente(r) => Some(estrellas(l, p, ancho)),
            Some(_) => (!sin_su_hueco(que, r)).then(|| el().w(ancho)),
            None => Some(comparten(s, l, r, ancho)),
        };
        // Sin columnas, «1080p · 6,9 GB · 1 en castellano» no entraba por tres puntos. Salen del hueco de delante de la
        // señal, que con su aire son dieciocho: ella no se mueve.
        let cede = if que.con_cifras || r.proyecto.is_some() {
            0.0
        } else {
            CEDE
        };
        fila = fila.children(celda.map(|celda| de_golpe(celda).key("comparten").ml(-cede)));
    }
    // En una lista la raya dice que falta el dato de esa columna; en una fila suelta no dice nada, ni en el apartado de
    // una fuente que no lo da de ninguno.
    let sin_dato = |lo_dice: fn(&Resultado) -> bool| {
        let nunca = match papel {
            Papel::Obra(o) | Papel::Copia(o, _) => o
                .fuente
                .is_some_and(|f| !s.resultados.iter().any(|r| r.esta_en(f) && lo_dice(r))),
            Papel::Suelta(..) => true,
        };
        if nunca { "" } else { "—" }.to_owned()
    };
    // Con clave: al abrir la ficha se quitan columnas, y las demás tienen que seguir siendo las mismas.
    let cifra = |clave: &'static str, texto: String, ancho: f32| {
        de_golpe(text(texto))
            .key(clave)
            .font(l.k.ty.ui)
            .font_features([(*b"tnum", 1)])
            .color(l.tk.tinta[1])
            .align(Align::End)
            .w(ancho)
    };
    if que.tamano {
        fila = fila.child(cifra(
            "tamano",
            tamano_de(s, r, fotos)
                .map_or_else(|| sin_dato(|r| r.hit.size.is_some()), formato::tamano),
            l.k.text_size(TAMANO),
        ));
    }
    if que.fecha {
        fila = fila.child(cifra(
            "fecha",
            r.hit.added.map_or_else(
                || sin_dato(|r| r.hit.added.is_some()),
                formato::fecha_publicada,
            ),
            l.k.text_size(FECHA),
        ));
    }
    match papel {
        Papel::Obra(obra) if obra.copias.len() > 1 => {
            fila = fila.child(
                copias(
                    s,
                    l,
                    obra,
                    (&titulo, &format!("{}{en_su_fuente}", r.hit.title)),
                    activa,
                    que,
                )
                .key("hueco-copias"),
            );
        }
        // El hueco de las copias es de todas las filas, para que las columnas no bailen.
        Papel::Obra(_) | Papel::Copia(..)
            if que.con_botones && titulos_y_resultados(s).is_some() =>
        {
            fila = fila.child(el().w(hueco_de_copias(l)).key("hueco-copias"));
        }
        _ => {}
    }
    // Con un episodio a la vista, la columna de seguir es de todas las filas.
    if que.con_botones && !matches!(papel, Papel::Suelta(..)) && hay_series(s) {
        let serie = match papel {
            Papel::Obra(obra) => serie_sin_boton(s, obra, r),
            Papel::Copia(..) | Papel::Suelta(..) => None,
        };
        fila = fila.child(
            row()
                .key("hueco-seguir")
                .w(l.k.text_size(SEGUIR))
                .justify_end()
                .children(serie.map(|serie| seguir(s, l, serie, activa))),
        );
    }
    let suelta = matches!(papel, Papel::Suelta(..));
    // Lo que se ve sin bajarlo lleva los dos botones. Con sitio, lo demás se puede dejar para esta noche.
    let publicaciones = !suelta && hay_publicaciones(s);
    if let Some(ver) = ver_ya(s, l, r, &en_su_fuente, activa).filter(|_| !suelta && !quitado) {
        fila = fila.child(ver.key("hueco-ver"));
    } else if publicaciones && !que.con_cifras {
        fila = fila.child(el().w(ACCION).key("hueco-ver"));
    } else if que.con_cifras && !suelta {
        let suya = matches!(papel, Papel::Obra(o) if !o.van_todas())
            && crate::noche::se_ofrece(r)
            && r.aviso.is_none()
            && !quitado
            && !ya_se_tiene(s, papel, r);
        fila = fila.child(
            el().w(ACCION)
                .h(ACCION)
                .center()
                .key("hueco-noche")
                .children(suya.then(|| {
                    super::noche::en_la_fila(l, r, &format!("{titulo}{en_su_fuente}"), activa)
                })),
        );
    }
    let fila = fila.child(
        // Mide siempre lo mismo, lleve el botón que lleve: de ella cuelgan todas las columnas.
        row()
            .key("accion")
            .min_w(que.accion)
            .min_h(ACCION)
            .items_center()
            .justify_end()
            .child(if quitado {
                // Sin botón: pedirlo otra vez daría lo mismo.
                let dicho = crate::idioma::dicho(undaload_engines::video::YA_NO_ESTA);
                el().w(ACCION)
                    .h(ACCION)
                    .center()
                    .help(dicho.clone())
                    .label(dicho)
                    .role("img")
                    .child(rune::icon(&icons::FALTA, 18.0).color(l.tk.tinta[2]))
            } else {
                accion(s, l, r, papel, que, &en_su_fuente, activa || suelta)
            }),
    );
    if marcado {
        fila.fill(l.tk.accent.alpha(0.12))
    } else if elegida {
        fila.fill(l.tk.fill[2])
    } else {
        fila.hover_fill(l.tk.fill[1])
    }
}

/// Con varios marcados, su casilla ocupa el sitio del dibujo, como en Descargas.
fn en_vez_de_su_dibujo(l: &Lienzo, alto: f32, marcado: bool, clave: String) -> El {
    let [ancho, alto] = super::vistazo::medidas(l, alto);
    el().shrink_by(0.0)
        .w(ancho)
        .h(alto)
        .center()
        .child(super::biblioteca::casilla_de(
            l,
            marcado,
            true,
            true,
            move |s, toque, tx| marcados::tocar_a_la_vista(s, &clave, toque, tx),
        ))
}

/// ¿Se tiene ya, o se está pidiendo, alguna de sus copias?
fn ya_se_tiene(s: &State, papel: Papel, r: &Resultado) -> bool {
    let una = |c: &Resultado| s.descarga_de(c).is_some() || s.altas.contains_key(&c.clave());
    match papel {
        Papel::Obra(obra) => copias_de(s, obra).any(una),
        Papel::Copia(..) | Papel::Suelta(..) => una(r),
    }
}

/// En estrecho, ¿cabe entero el nombre con `boton` escrito al lado? Si no, la palabra sobra: el nombre manda.
fn cabe_el_nombre(s: &State, l: &Lienzo, nombre: &str, boton: &str, que: Columnas) -> bool {
    /// La punta del botón, su aire y el de los lados.
    const LO_DEMAS: f32 = 22.0;
    let suyo = super::descargas::mide(boton, l.k.ty.text_small_medium) + LO_DEMAS + ENTRE;
    let ver = if hay_publicaciones(s) {
        ACCION + ENTRE
    } else {
        0.0
    };
    super::descargas::mide(nombre, l.k.ty.ui_medium) <= ancho_del_nombre(s, l, que) - ver - suyo
}

/// El botón que enseña o recoge las copias de una obra. `nombre` es el que se lee en la fila; `titulo`, el que se dice.
fn copias(
    s: &State,
    l: &Lienzo,
    obra: &Obra,
    (nombre, titulo): (&str, &str),
    activa: bool,
    que: Columnas,
) -> El {
    let n = obra.copias.len();
    let abierta = s.obras_abiertas.contains(&obra.clave);
    let clave = obra.clave.clone();
    let entero = if obra.son_fotos() {
        tf!("{n} fotos")
    } else if obra.son_trozos() {
        tf!("{n} trozos")
    } else {
        tf!("{n} versiones")
    };
    // Un número solo no dice de qué. Con cien o más taparía la fecha, y lo dice al señalarlo.
    let con_palabra = !que.con_cifras || n < 100;
    let mut visto = if !con_palabra {
        n.to_string()
    } else if obra.son_fotos() || obra.son_trozos() {
        entero.clone()
    } else {
        tf!("{} copias", n)
    };
    if !que.con_botones && !cabe_el_nombre(s, l, nombre, &visto, que) {
        visto = n.to_string();
    }
    let boton = Button::new(crate::idioma::dicho(visto))
        // Con la palabra, la punta es como las de la cabecera.
        .trailing_with(punta_de(abierta, if con_palabra { 12.0 } else { 14.0 }))
        .variant(ButtonVariant::Ghost)
        .control_size(if con_palabra {
            rune_kit::ControlSize::Small
        } else {
            rune_kit::ControlSize::Regular
        })
        .on_press(move |s: &mut State| s.alternar_obra(&clave))
        .build(&l.k)
        .key("copias")
        .label(crate::idioma::dicho(tf!(
            "{} las {n} {} de {titulo}",
            if abierta { t!("Recoger") } else { t!("Ver") },
            if obra.son_fotos() {
                t!("fotos de la serie")
            } else if obra.son_trozos() {
                t!("partes")
            } else {
                t!("versiones")
            }
        )))
        .help(crate::idioma::dicho(entero))
        // Solo la fila en la que se está entra en el recorrido del tabulador.
        .focus_group_item(false)
        .tab_index(if activa { 0 } else { -1 });
    // Sin columnas ocupa lo suyo, y cede el nombre.
    if !que.con_botones {
        return row()
            .shrink_by(0.0)
            .child(boton.px(4.0).gap(2.0).shrink_by(0.0));
    }
    let hueco = row().w(hueco_de_copias(l));
    if con_palabra {
        // Asoma por los dos lados de su hueco, hasta quedar en medio de la fecha y la luna: ninguna columna se mueve. Va
        // recogido, para que no parezca parte de la fecha, y con el aire justo para no taparlas al señalarlo. Con la
        // ficha al lado, en medio de cuánta gente y el botón de bajar.
        let corrido = if que.con_cifras { 12.0 } else { 6.0 };
        hueco
            .justify_center()
            .child(boton.px(4.0).gap(2.0).ml(corrido).shrink_by(0.0))
    } else {
        hueco.justify_end().child(boton)
    }
}

/// La serie de esta obra, si ninguna de arriba es de la misma: un botón por serie basta.
fn serie_sin_boton<'a>(s: &State, obra: &Obra, r: &'a Resultado) -> Option<&'a str> {
    let serie = crate::cobertura::serie_para_seguir(s, r)?;
    let ya = s
        .grupos
        .iter()
        .take_while(|otra| otra.clave != obra.clave)
        .filter_map(|otra| s.resultados.get(otra.recomendada))
        .any(|otro| {
            seguimiento::serie_de(otro).is_some_and(|suya| suya.eq_ignore_ascii_case(serie))
        });
    (!ya).then_some(serie)
}

/// Seguir la serie desde la fila de un episodio.
fn seguir(s: &State, l: &Lienzo, serie: &str, activa: bool) -> El {
    let seguida = runtime::sigue_serie(s, serie);
    let dicho = if seguida {
        tf!("Dejar de seguir {serie}")
    } else {
        tf!("Seguir {serie}: avisa de los episodios nuevos")
    };
    let serie = serie.to_owned();
    Button::new(crate::idioma::dicho(if seguida {
        t!("Siguiendo")
    } else {
        t!("Seguir"; "a alguien")
    }))
    .variant(ButtonVariant::Ghost)
    .on_press(move |s: &mut State| runtime::alternar_serie(s, &serie))
    .build(&l.k)
    .key("seguir")
    .help(crate::idioma::dicho(dicho.clone()))
    .label(crate::idioma::dicho(dicho))
    // Solo la fila en la que se está entra en el recorrido del tabulador.
    .focus_group_item(false)
    .tab_index(if activa { 0 } else { -1 })
}

/// ¿Hay algo que se pueda ver sin bajarlo? Entonces la columna de su botón es de todas las filas.
fn hay_publicaciones(s: &State) -> bool {
    s.resultados
        .iter()
        .any(|r| consultor::pagina_de_video(&r.hit).is_some())
}

/// Verlo o escucharlo ya, sin bajarlo.
fn ver_ya(s: &State, l: &Lienzo, r: &Resultado, en_su_fuente: &str, activa: bool) -> Option<El> {
    let p = crate::reproduccion::Publicacion::de(s, r)?;
    let titulo = format!("{}{en_su_fuente}", r.hit.title);
    let dicho = if p.de_audio {
        tf!("Escuchar {} sin descargar", titulo)
    } else {
        tf!("Ver {} sin descargar", titulo)
    };
    let destino = r.clone();
    let boton = IconButton::new(&icons::SEGUIR)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(rune_kit::ControlSize::Large)
        .dice(dicho)
        .on_press(move |s: &mut State| {
            // Si falta lo de vídeo, se abre la ficha: su botón dice cuánto se baja antes.
            if s.entorno.motores().videos().is_some_and(|v| v.listo()) {
                crate::reproduccion::ver_en_linea(s, p.clone());
            } else {
                s.abrir_ficha(&destino);
            }
        })
        .build(&l.k)
        .focus_group_item(false)
        .tab_index(if activa { 0 } else { -1 });
    Some(boton)
}

/// Lo que toca hacer con un programa desde su fila. De uno que no es de fiar, nada hasta que se lea por qué.
fn lo_de_un_programa(s: &State, r: &Resultado, papel: Papel) -> Option<Toca> {
    match papel {
        Papel::Suelta(..) => None,
        _ => programas::visto::que_toca(s, r).filter(|_| r.aviso.is_none()),
    }
}

/// Lo que se hace con un programa. Con letras, y una sola palabra, lo que lo deja listo para usar: «Instalar», «Actualizar» o
/// «Abrir». Del que solo se descarga o hay que ir a su web, el mismo dibujo que en las demás filas: por qué no se instala lo
/// dice su segunda línea. Ninguna columna se mueve. Si la palabra no cabe, también el dibujo, que lo dice al señalarlo.
fn de_un_programa(
    s: &State,
    l: &Lienzo,
    r: &Resultado,
    papel: Papel,
    toca: Toca,
    con_cifras: bool,
    en_su_fuente: &str,
) -> El {
    let titulo = format!("{}{en_su_fuente}", r.hit.title);
    // La copia abierta bajo su obra no puede llamarse igual que el botón de la obra.
    let de = match papel {
        Papel::Copia(..) => t!("la copia "),
        Papel::Obra(_) | Papel::Suelta(..) => "",
    };
    let (corto, entero, icono) = match &toca {
        Toca::Instalar => (
            t!("Instalar"),
            tf!("Descargar e instalar {de}{}", titulo),
            &icons::DESCARGA,
        ),
        Toca::Actualizar => (
            t!("Actualizar"),
            tf!("Actualizar {de}{}", titulo),
            &icons::DESCARGA,
        ),
        Toca::Descargar => (
            t!("Descargar"),
            tf!("Descargar {de}{}", titulo),
            &icons::DESCARGA,
        ),
        Toca::Abrir(_) => (t!("Abrir"), tf!("Abrir {de}{}", titulo), &icons::ABRIR),
        Toca::Web(_) => (
            t!("Abrir su web"),
            tf!("Abrir la web de {de}{}", titulo),
            &icons::ABRIR,
        ),
    };
    let con_letras = !matches!(toca, Toca::Descargar | Toca::Web(_));
    // Al lado de otros que se instalan, por qué este no.
    let por_que = match &toca {
        Toca::Descargar => Some(programas::visto::por_que_se_descarga(s, r)),
        Toca::Web(_) => Some(t!(
            "Ahora mismo no publica un instalador para Mac que se pueda comprobar"
        )),
        _ => None,
    };
    // De quien solo publica para Intel, lo mismo que en su ficha.
    let intel = programas::visto::para_intel(s, r).cloned();
    let destino = r.clone();
    let hacer = move |s: &mut State, tx: &mut Tx| match &toca {
        Toca::Instalar | Toca::Actualizar => {
            programas::bajar(s, &destino, programas::Que::ParaMac, true);
        }
        Toca::Descargar if programas::visto::solo_codigo(s, &destino) => {
            programas::bajar(s, &destino, programas::Que::Codigo, false);
        }
        Toca::Descargar => match &intel {
            Some(suyo) => {
                programas::bajar(s, &destino, programas::Que::Archivo(suyo.clone()), false);
            }
            None => runtime::descargar(s, &destino),
        },
        Toca::Abrir(ruta) => programas::visto::abrir_instalada(s, ruta, tx),
        Toca::Web(url) => crate::navegador::puente::abrir_web(s, url, tx),
    };
    // Con el aire de los lados.
    let mide = rune::text::measure(corto, &[], l.k.ty.small_medium, None)
        .0
        .ceil()
        + 8.0;
    if !con_letras || mide > LETRAS {
        return IconButton::new(icono)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(rune_kit::ControlSize::Large)
            .dice_corto(
                &por_que.map_or_else(|| corto.to_owned(), |p| format!("{corto}. {p}")),
                entero,
            )
            .on_press(hacer)
            .build(&l.k);
    }
    // Como «3 copias»: letras, sin fondo hasta que se señala.
    let boton = Button::new(corto)
        .variant(ButtonVariant::Ghost)
        .control_size(rune_kit::ControlSize::Small)
        .on_press(hacer)
        .build(&l.k)
        .key("lo-que-toca")
        .label(crate::idioma::dicho(entero))
        .px(4.0)
        .shrink_by(0.0);
    // Con columnas asoma por delante de la suya, sobre el hueco de la luna.
    if con_cifras {
        boton.ml(-(mide - ACCION).max(0.0))
    } else {
        boton
    }
}

/// Descargar, o en qué punto está.
fn accion(
    s: &State,
    l: &Lienzo,
    r: &Resultado,
    papel: Papel,
    que: Columnas,
    en_su_fuente: &str,
    activa: bool,
) -> El {
    let hueco = el().w(ACCION).h(ACCION).center();
    let toca = lo_de_un_programa(s, r, papel);
    let con_letras = |toca: Toca| {
        de_un_programa(s, l, r, papel, toca, que.con_cifras, en_su_fuente)
            .focus_group_item(false)
            .tab_index(if activa { 0 } else { -1 })
    };
    // Puesto ya, que esté también en Descargas es lo de menos.
    if let Some(toca @ Toca::Abrir(_)) = toca {
        return con_letras(toca);
    }
    if let Papel::Obra(fotos) = papel
        && fotos.van_todas()
    {
        let quedan: Vec<Resultado> = copias_de(s, fotos)
            .filter(|c| s.descarga_de(c).is_none() && !s.altas.contains_key(&c.clave()))
            .cloned()
            .collect();
        if quedan.is_empty() {
            return hueco
                .help(t!("En Descargas"))
                .label(t!("En Descargas"))
                .role("img")
                .child(rune::icon(&icons::DESCARGA, 18.0).color(l.tk.accent));
        }
        return IconButton::new(&icons::DESCARGA)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(rune_kit::ControlSize::Large)
            .dice(if fotos.son_trozos() {
                format!(
                    "{}{en_su_fuente}",
                    tf!("Descargar los {} trozos", quedan.len())
                )
            } else {
                format!(
                    "{}{en_su_fuente}",
                    tf!("Descargar las {} imágenes", quedan.len())
                )
            })
            .on_press(move |s: &mut State| runtime::descargar_todas(s, &quedan))
            .build(&l.k)
            .focus_group_item(false)
            .tab_index(if activa { 0 } else { -1 });
    }
    // De una obra vale cualquiera de sus copias: ya se tiene o se está bajando.
    let descarga = match papel {
        Papel::Obra(obra) => obra
            .copias
            .iter()
            .filter_map(|&i| s.resultados.get(i))
            .find_map(|copia| s.descarga_de(copia)),
        Papel::Copia(..) | Papel::Suelta(..) => s.descarga_de(r),
    };
    if let Some(descarga) = descarga {
        let (icono, tinte, texto) = crate::descarga::en_breve(s, &descarga);
        // De la que ha fallado, por qué.
        let texto = crate::idioma::dicho(match crate::descarga::situacion(s, &descarga) {
            crate::descarga::Situacion::Parada(motivo) => motivo,
            _ => texto.to_owned(),
        });
        return hueco
            .help(texto.clone())
            .label(texto)
            .role("img")
            .child(rune::icon(icono, 18.0).color(super::descargas::color(l, tinte)));
    }
    if s.altas.get(&r.clave()).is_some_and(|a| a.fallo.is_none()) {
        return hueco.label(t!("Añadiendo")).role("img").child(olita(l));
    }
    if r.aviso.is_some() {
        // De un toque no: antes, que se lea por qué no es de fiar. En su ficha se puede bajar.
        return hueco;
    }
    if let Some(toca) = toca {
        return con_letras(toca);
    }
    let boton = |icono| {
        IconButton::new(icono)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(rune_kit::ControlSize::Large)
    };
    // La copia abierta bajo su obra no puede llamarse igual que el botón de la obra.
    let de = match papel {
        Papel::Copia(..) => t!("la copia "),
        Papel::Obra(_) | Papel::Suelta(..) => "",
    };
    if !r
        .juego
        .as_ref()
        .is_none_or(|j| j.vigente(consultor::ahora()))
    {
        return hueco;
    }
    let con_su_papel = |elemento: El| match papel {
        Papel::Suelta(..) => elemento,
        _ => elemento
            .focus_group_item(false)
            .tab_index(if activa { 0 } else { -1 }),
    };
    let elemento = if r.partida().is_some() {
        super::juegos::icono_de_jugar(s, l, r, de)
    } else if !r.descargable() {
        let Some(url) = r.web() else {
            return hueco;
        };
        let titulo = format!("{}{en_su_fuente}", r.hit.title);
        boton(&icons::ABRIR)
            .dice_corto(t!("Abrir su web"), tf!("Abrir la web de {de}{}", titulo))
            .on_press(super::buscar::abrir_web(url.to_owned()))
            .build(&l.k)
    } else {
        let destino = r.clone();
        let titulo = format!("{}{en_su_fuente}", r.hit.title);
        let corto = if s.preferencias.privada && r.entre_todos() {
            t!("Descargar por tu conexión: no puede ir por Tor")
        } else {
            t!("Descargar")
        };
        boton(&icons::DESCARGA)
            .dice_corto(corto, tf!("Descargar {de}{}", titulo))
            .on_press(move |s: &mut State| runtime::descargar(s, &destino))
            .build(&l.k)
    };
    con_su_papel(elemento)
}

/// El nombre entero, para cuando se deja el puntero: de un programa, el de su archivo.
fn de_que_archivo(r: &Resultado, titulo: &str) -> String {
    if crate::aqui::es_programa(r) && r.proyecto.is_none() {
        undaload_sources::texto::al_derecho(&r.hit.title)
    } else {
        titulo.to_owned()
    }
}

/// De un juego, la fila cuenta otras cosas.
fn buscando_juegos(s: &State) -> bool {
    s.busqueda
        .as_ref()
        .is_some_and(|b| b.categoria == Some(Category::Games))
}

/// Cuántas obras y cuántos resultados hay, si no es lo mismo.
pub(super) fn titulos_y_resultados(s: &State) -> Option<(usize, usize)> {
    // Por fuentes, una obra sale en el apartado de cada una que la da: se cuenta una vez.
    let obras = if filtros::ordena_por(s, Orden::Fuente) {
        let claves: std::collections::HashSet<&str> =
            s.grupos.iter().map(|g| g.clave.as_str()).collect();
        claves.len()
    } else {
        s.grupos.len()
    };
    let total = s.resultados.len();
    (obras < total).then_some((obras, total))
}

/// De un programa que no es para Mac, para qué es y cómo se usaría aquí. Si su nombre ya lo dice, solo lo segundo.
fn no_es_de_aqui(r: &Resultado) -> Option<String> {
    if !crate::aqui::es_programa(r) {
        return None;
    }
    let como = crate::aqui::como_se_usa(r)?;
    let Some(sistema) = crate::aqui::sistemas(r).first().map(|s| s.nombre()) else {
        return Some(como.to_owned());
    };
    if crate::aqui::programa(r).is_some_and(|p| p.aparte) {
        return Some(como.to_owned());
    }
    Some(if obra::de_resultado(r).ends_with(sistema) {
        como.to_owned()
    } else {
        tf!("Para {sistema}")
    })
}

/// Por qué va delante un resultado, si es la copia que encabeza su obra: la recomendada de la lista o, en las demás, en
/// qué gana a las otras.
pub(super) fn motivo_de(s: &State, r: &Resultado) -> Option<String> {
    let propia = r.clave();
    let obra = s
        .grupos
        .iter()
        .find(|g| s.resultados.get(g.recomendada).map(Resultado::clave) == Some(propia.clone()))?;
    if let Some(x) = s.recomendada.as_ref().filter(|x| x.obra == obra.clave) {
        return Some(tf!("Recomendada: {}", x.motivo));
    }
    agrupar::razones(&s.resultados, obra).map(|r| tf!("Va delante: {r}"))
}

/// Las copias de la obra de un resultado, sin él: para su ficha.
pub(super) fn otras_copias<'a>(s: &'a State, r: &Resultado) -> Vec<&'a Resultado> {
    let clave = agrupar::clave_de(r);
    let propia = r.clave();
    if s.busqueda.is_none() {
        // Del escaparate se ofrece una copia de cada juego: aquí están las demás.
        let de_casa = s.escaparate.jugables.iter().flatten().flatten();
        return de_casa
            .filter(|o| o.hit.title == r.hit.title && o.clave() != propia)
            .collect();
    }
    // Por fuentes va en varios apartados, cada uno con las suyas.
    let copias: std::collections::BTreeSet<usize> = s
        .grupos
        .iter()
        .filter(|g| g.clave == clave)
        .flat_map(|g| g.copias.iter().copied())
        .collect();
    copias
        .into_iter()
        .filter_map(|i| s.resultados.get(i))
        .filter(|o| o.clave() != propia)
        .collect()
}
