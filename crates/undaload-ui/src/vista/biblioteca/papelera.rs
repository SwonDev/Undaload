//! Lo que la app ha llevado a la Papelera y sigue allí. Se devuelve con un clic; borrarlo pregunta antes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::idioma::text;
use rune::{El, GrowthSpec, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize};
use undaload_engines::manager::Papelera;
use undaload_sources::Category;

use crate::biblioteca::{self, Lectura, acciones};
use crate::menus::{self, Sobre};
use crate::state::State;
use crate::vista::marea::{self, Mar};
use crate::vista::piezas::{Desliza, ancho_panel, dato, margen, percance, sin_respuesta, vacio};
use crate::vista::{Lienzo, portadas};
use crate::{estampas, formato};

const LINEA: f32 = 52.0;
/// Con más, debajo no cabe agua.
pub(super) const POCAS: usize = 6;
/// Lo que hay encima de la lista: la cabecera y lo que se libera.
const LO_DE_ARRIBA: f32 = 120.0;
/// La portada de cada cosa.
const DIBUJO: [f32; 2] = [48.0, 34.0];

/// El agua que cabe debajo de la lista.
pub(in crate::vista) fn mar(s: &State, l: &Lienzo) -> Mar {
    let lineas = s.biblioteca.papelera.len() as f32 * LINEA;
    marea::la_que_cabe(l.alto - l.flota - l.k.text_size(LO_DE_ARRIBA + lineas))
}

/// No se ha podido leer, y no hay nada de antes que enseñar.
pub(in crate::vista) fn sin_leer(s: &State) -> bool {
    let b = &s.biblioteca;
    b.sitio == biblioteca::Sitio::Papelera && b.papelera.is_empty() && b.papelera_fallo.is_some()
}

pub(super) fn papelera(s: &State, l: &Lienzo) -> El {
    let hay = &s.biblioteca.papelera;
    let otra_vez = || {
        Button::new(t!("Reintentar"))
            .on_press(acciones::releer_papelera)
            .build(&l.k)
            .label(t!("Volver a leer la Papelera"))
            .key("releer-papelera")
    };
    if hay.is_empty()
        && let Some(motivo) = &s.biblioteca.papelera_fallo
    {
        return sin_respuesta(
            s,
            l,
            t!("No se ha podido leer lo que hay en la Papelera"),
            &tf!("Lo que tiraste sigue en ella: {motivo}."),
            Some(otra_vez()),
        );
    }
    if hay.is_empty() {
        return vacio(
            s,
            l,
            t!("No hay nada tirado desde aquí"),
            &las_idas(s).unwrap_or_else(|| {
                t!(
                    "Lo que mandes a la Papelera desde Undaload aparece aquí hasta que la vacíes, y vuelve a \
                     su sitio con un clic. Lo que tenía malware va solo a la del Mac."
                )
                .to_owned()
            }),
            None,
        );
    }
    let todos: Vec<i64> = hay.iter().map(|p| p.apunte).collect();
    // Como lo dice la pregunta de «Vaciar».
    let bytes = s.biblioteca.recupera_la_papelera(&todos);
    let con_nombres = crate::adultos::se_leen_en_la_papelera(s);
    // Con todo lo demás se leen siempre: no hay nada que ocultar.
    let sin_nombre = !crate::adultos::con_lo_demas(s)
        && hay
            .iter()
            .any(|p| biblioteca::tirado_de_adultos(&s.biblioteca, p));
    let hay = Rc::new(hay.clone());
    let (claves, lienzo) = (Rc::clone(&hay), l.clone());
    let estrecho = ancho_panel(s, l) < 620.0;
    let alto = l.k.text_size(LINEA);
    col()
        .key("papelera")
        .w_full()
        .h_full()
        .children(s.biblioteca.papelera_fallo.as_ref().map(|motivo| {
            let dicho = tf!("No se ha podido volver a leer, y esto puede haber cambiado: {motivo}");
            el().w_full()
                .px(margen(l))
                .child(percance(l, "papelera-sin-leer", dicho, [otra_vez()]))
        }))
        .child(
            row()
                .w_full()
                .px(margen(l))
                .pb(10.0)
                .gap(12.0)
                .items_center()
                .child(
                    dato(l, tf!("{} se liberan al vaciarla", formato::tamano(bytes)))
                        .grow(1.0)
                        .max_lines(0),
                )
                // Sin saber cuál es cuál no se puede devolver el que se tiró sin querer.
                .children(sin_nombre.then(|| {
                    Button::new(crate::idioma::dicho(if con_nombres {
                        t!("Ocultar los nombres")
                    } else {
                        t!("Ver los nombres")
                    }))
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press(|s: &mut State| {
                        if crate::candado::cerrado(s) {
                            return crate::candado::pedir(s, crate::candado::Para::Ver);
                        }
                        s.biblioteca.con_nombres = !s.biblioteca.con_nombres;
                    })
                    .build(&l.k)
                    .label(crate::idioma::dicho(if con_nombres {
                        t!("Ocultar cómo se llama lo de Adultos")
                    } else {
                        t!("Ver cómo se llama lo de Adultos")
                    }))
                    .key("ver-nombres")
                }))
                .child(
                    Button::new(t!("Vaciar…"))
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut State| {
                            acciones::preguntar_vaciar(s, todos.clone());
                        })
                        .build(&l.k)
                        .label(t!("Vaciar: borrar para siempre lo tirado desde Undaload"))
                        .key("vaciar-papelera"),
                ),
        )
        .child(
            col()
                .key("lista-papelera")
                .role("list")
                .label(t!("Papelera"))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(margen(l))
                .pb(24.0)
                .deslizar(l)
                .child(
                    col()
                        .key("lineas-papelera")
                        .w_full()
                        .growth(GrowthSpec::default())
                        .virtual_rows(
                            hay.len(),
                            alto,
                            move |_: &State, i| format!("tirado-{}", claves[i].a.display()).into(),
                            move |s: &State, i| {
                                let aparte = !crate::adultos::se_leen_en_la_papelera(s)
                                    && biblioteca::tirado_de_adultos(&s.biblioteca, &hay[i]);
                                linea(s, &lienzo, &hay[i], i, estrecho, alto, aparte)
                            },
                        ),
                ),
        )
}

/// Que lo que había ya no está, sin que lo sacara la app.
fn las_idas(s: &State) -> Option<String> {
    let (cuantas, cuando) = s.biblioteca.papelera_idas?;
    let cuando = formato::fecha_y_hora(cuando);
    Some(match cuantas {
        1 => tf!(
            "Había 1 archivo y ya no está: la Papelera se ha vaciado desde el Mac, no desde Undaload. Visto {cuando}."
        ),
        n => tf!(
            "Había {} archivos y ya no están: la Papelera se ha vaciado desde el Mac, no desde Undaload. Visto {cuando}.",
            formato::cantidad(n as u64)
        ),
    })
}

/// Lo que se leyó de él cuando estaba en la Biblioteca, para que lleve el mismo dibujo.
fn leida(de: &Path) -> Rc<Lectura> {
    /// Leer un nombre cuesta, y se pide en cada fotograma.
    const GUARDADAS: usize = 1_000;
    thread_local! {
        static LEIDAS: RefCell<HashMap<PathBuf, Rc<Lectura>>> = RefCell::new(HashMap::new());
    }
    LEIDAS.with_borrow_mut(|leidas| {
        if let Some(leida) = leidas.get(de) {
            return Rc::clone(leida);
        }
        if leidas.len() >= GUARDADAS {
            leidas.clear();
        }
        let leida = Rc::new(Lectura::de(de, false, &[]));
        leidas.insert(de.to_owned(), Rc::clone(&leida));
        leida
    })
}

/// Qué era, a media luz: ya no está en su sitio.
fn dibujo(s: &State, l: &Lienzo, p: &Papelera, de_adultos: bool) -> El {
    let leida = leida(&p.de);
    let titulo = leida.titulo.as_str();
    let tema = if de_adultos {
        // De lo que no se puede leer no se deja ver ni el dibujo que le toca.
        portadas::Tema::de(estampas::obra(Category::Adult, ""), "")
    } else {
        portadas::Tema::de(leida.clase.obra(titulo), titulo)
    };
    portadas::portada(s, l, tema, DIBUJO, l.tk.r_chip)
        .opacity(0.6)
        .inert()
        .a11y_hidden()
}

fn linea(
    s: &State,
    l: &Lienzo,
    p: &Papelera,
    i: usize,
    estrecho: bool,
    alto: f32,
    de_adultos: bool,
) -> El {
    let nombre = if de_adultos {
        t!("Algo de Adultos").to_owned()
    } else {
        p.nombre()
    };
    let carpeta = p.de.parent().unwrap_or(&p.de);
    let dia = formato::fecha(p.cuando);
    let (apunte, borrar) = (p.apunte, p.apunte);
    let mut fila = row()
        .key(format!("tirado-{}", p.a.display()))
        .role("listitem")
        .on_secondary_press(menus::al_pulsar(Sobre::Tirado(p.apunte)))
        .w_full()
        .h(alto)
        .px(4.0)
        .gap(12.0)
        .items_center();
    if i > 0 {
        fila = fila.child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h(1.0)
                .inert()
                .fill(l.tk.line[0])
                .hairline(),
        );
    }
    fila.child(dibujo(s, l, p, de_adultos))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(nombre.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(
                    dato(
                        l,
                        if de_adultos {
                            dia
                        } else {
                            tf!("{dia} · estaba en {}", formato::ruta_visible(carpeta))
                        },
                    )
                    .color(l.tk.tinta[2])
                    .truncate(),
                ),
        )
        .children((!estrecho).then(|| dato(l, formato::tamano(p.tamano))))
        .child(
            Button::new(t!("Devolver"))
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut State| acciones::devolver(s, apunte))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Devolver {nombre}")))
                .key("devolver"),
        )
        .children((!estrecho).then(|| {
            Button::new(t!("Borrar…"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut State| acciones::preguntar_vaciar(s, vec![borrar]))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Borrar para siempre {nombre}")))
                .key("borrar")
        }))
}
