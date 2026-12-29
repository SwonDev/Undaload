//! Por columnas, como en el Finder: qué clase, de qué serie, cuál, y su ficha al final.

use crate::idioma::text;
use rune::{El, GrowthSpec, KeyEvent, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::biblioteca::{self, Camino, Clase, Sitio, acciones, al_lado};
use crate::formato;
use crate::icons;
use crate::menus::{self, Hoja, Linea};
use crate::state::State;
use crate::vista::Lienzo;
use crate::vista::piezas::{Desliza, ancho_panel};

const FILA: f32 = 32.0;

/// `libre` es lo que deja la ficha, que va al lado y desde arriba, como en las demás vistas.
pub(super) fn columnas(s: &State, l: &Lienzo, libre: f32) -> El {
    let b = &s.biblioteca;
    let raya = || el().w(1.0).h_full().fill(l.tk.line[0]);
    // El lateral ya lista las clases, con lo que hay de cada una: aquí sería la misma lista al lado. Si no se ha
    // entrado por él en una, la que se mira va de título en la primera columna, y ahí se cambia.
    let con_lateral = !l.compacto && l.ancho - ancho_panel(s, l) > 100.0;
    let en_una = matches!(b.sitio, Sitio::Clase(_));
    let sin_clases = con_lateral && b.camino.clase.is_some();
    let (clases, grupos) = if sin_clases {
        (None, libre * 0.45)
    } else {
        (Some(libre * 0.31), libre * 0.31)
    };
    let mut cual = b
        .camino
        .clase
        .filter(|_| sin_clases && !en_una)
        .map(|clase| elegir_clase(l, clase));
    let mut todo = row().key("columnas-biblioteca").w_full().h_full();
    if let Some(clases) = clases {
        todo = todo
            .child(columna(l, t!("Clase"), None, clases).child(las_clases(s, l, !con_lateral)))
            .child(raya());
    }
    let hay_grupos = b
        .camino
        .clase
        .map(|c| biblioteca::grupos_de(b, c))
        .unwrap_or_default();
    let clase = b.camino.clase;
    if let Some(clase) = clase.filter(|_| !hay_grupos.is_empty()) {
        todo = todo
            .child(
                columna(l, nombre_de_grupo(clase), cual.take(), grupos).child(los_grupos(
                    s,
                    l,
                    clase,
                    &hay_grupos,
                )),
            )
            .child(raya());
    }
    if clase.is_some() {
        todo = todo.child(
            columna(l, t!("Archivo"), cual.take(), 0.0)
                .grow(1.0)
                .min_w(0.0)
                .child(los_archivos(s, l)),
        );
    }
    todo
}

/// El botón que dice la clase que se mira, cuando no está su columna.
const ANCLA: &str = "clase-de-columnas";

/// La clase que se mira, y cambiarla.
fn elegir_clase(l: &Lienzo, clase: Clase) -> El {
    Button::new(crate::idioma::dicho(clase.titulo()))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .trailing_with(|tinta| icon(&icons::PUNTA_ABAJO, 14.0).color(tinta))
        .on_press(|s: &mut State, tx: &mut Tx| {
            let puesta = s.biblioteca.camino.clase;
            let lineas = clases_con_algo(s).map(|(c, _)| {
                Linea::nueva(c.id(), c.titulo())
                    .icono(c.icono())
                    .marcada(puesta == Some(c))
            });
            let hoja = Hoja::de(lineas.collect());
            menus::abrir_hoja(s, hoja, ANCLA, tx, |s: &mut State, elegida, _| {
                if let Some(c) = Clase::de_id(elegida) {
                    ir_a_clase(s, c);
                }
            });
        })
        .build(&l.k)
        .label(crate::idioma::dicho(tf!(
            "Se ven {}. Cambiar",
            formato::minuscula(clase.titulo())
        )))
        .key(ANCLA)
}

/// Las que tienen algo, con cuánto.
fn clases_con_algo(s: &State) -> impl Iterator<Item = (Clase, usize)> + '_ {
    s.preferencias
        .biblioteca
        .clases()
        .into_iter()
        .filter_map(|c| Some((c, s.biblioteca.cuentas.clases.get(&c)?.0)))
}

fn ir_a_clase(s: &mut State, c: Clase) {
    s.biblioteca.camino = Camino {
        clase: Some(c),
        grupo: biblioteca::grupos_de(&s.biblioteca, c)
            .first()
            .map(|(g, _)| g.clave.clone()),
    };
    elegir_primero(s);
}

fn nombre_de_grupo(clase: Clase) -> &'static str {
    match clase {
        Clase::Series => t!("Temporada"),
        Clase::Musica => t!("Disco"),
        Clase::Comics => t!("Serie"),
        Clase::Imagenes => t!("Carpeta"),
        _ => t!("Grupo"),
    }
}

/// `cual` va en vez del título cuando es además con lo que se elige la clase.
fn columna(l: &Lienzo, titulo: &'static str, cual: Option<El>, ancho: f32) -> El {
    let nombre = cual.unwrap_or_else(|| {
        text(titulo)
            .role("heading")
            .font(l.k.ty.text_small_medium)
            .color(l.tk.tinta[2])
            .px(8.0)
    });
    let c = col()
        .key(format!("columna-{titulo}"))
        .h_full()
        .px(8.0)
        // Todos en el mismo renglón, lleve botón o no.
        .child(
            row()
                .h(l.k.text_size(26.0))
                .mb(2.0)
                .items_center()
                .child(nombre),
        );
    if ancho > 0.0 { c.w(ancho) } else { c }
}

fn fila(
    l: &Lienzo,
    clave: String,
    icono: &'static rune::Icon,
    nombre: String,
    detalle: String,
    puesta: bool,
    sigue: bool,
) -> El {
    // Se llama igual que su fila del lateral, y no es la misma.
    let dicho = if sigue {
        tf!("Abrir {nombre}, {detalle}")
    } else {
        format!("{nombre}, {detalle}")
    };
    let detalle = (!detalle.is_empty()).then_some(detalle);
    let fila = row()
        .key(clave)
        .w_full()
        .h(l.k.text_size(FILA))
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .role("option")
        .focusable(sigue)
        .label(crate::idioma::dicho(dicho))
        .a11y_selected(puesta)
        .child(icon(icono, l.dibujo(16.0)).color(if puesta { l.tk.accent } else { l.tk.tinta[2] }))
        .child(
            text(nombre)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .children(detalle.map(|detalle| {
            text(detalle)
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[2])
        }))
        .children(sigue.then(|| icon(&icons::DESPLEGAR, l.dibujo(11.0)).color(l.tk.tinta[2])));
    if puesta {
        fila.fill(l.tk.sel_bg()).border(1.0, l.tk.line[0])
    } else {
        fila.hover_fill(l.tk.fill[1])
    }
}

/// `se_queda`: al elegir una, la columna sigue ahí. Si se va, las flechas solo pasan de una a otra y se elige con Intro: eligiendo al
/// pasar, la primera se llevaba la columna y a las demás no se llegaba.
fn las_clases(s: &State, l: &Lienzo, se_queda: bool) -> El {
    let b = &s.biblioteca;
    let lista = col()
        .key("clases")
        .role("listbox")
        .label(t!("Clase"))
        .focus_group()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pb(16.0)
        .gap(2.0)
        .deslizar(l)
        .children(clases_con_algo(s).map(|(c, n)| {
            fila(
                l,
                format!("clase-{}", c.id()),
                c.icono(),
                c.titulo().to_owned(),
                formato::cantidad(n as u64),
                b.camino.clase == Some(c),
                true,
            )
            .on_press(move |s: &mut State, tx: &mut Tx| {
                ir_a_clase(s, c);
                if !se_queda && tx.focus_visible() {
                    tx.focus_when_shown(ANCLA, true);
                }
            })
        }));
    if se_queda {
        lista.focus_follows()
    } else {
        lista
    }
}

fn los_grupos(
    s: &State,
    l: &Lienzo,
    clase: Clase,
    hay: &[(biblioteca::lectura::Grupo, usize)],
) -> El {
    let sueltos = s
        .biblioteca
        .fichas
        .iter()
        .any(|f| f.l.clase == clase && f.l.grupo.is_none() && f.e.tirado == 0 && !f.adulta);
    let puesto = &s.biblioteca.camino.grupo;
    let grupo = |clave: Option<String>, nombre: String, detalle: String| {
        let ir = clave.clone();
        fila(
            l,
            format!("grupo-{}", clave.as_deref().unwrap_or("sueltos")),
            &icons::CARPETA,
            nombre,
            detalle,
            *puesto == clave,
            true,
        )
        .on_press(move |s: &mut State| {
            s.biblioteca.camino.grupo.clone_from(&ir);
            elegir_primero(s);
        })
    };
    let (hay, lienzo_de) = (hay.to_vec(), grupo);
    let mut filas: Vec<El> = hay
        .into_iter()
        .map(|(g, n)| lienzo_de(Some(g.clave), g.titulo, formato::cantidad(n as u64)))
        .collect();
    if sueltos {
        filas.push(lienzo_de(
            None,
            t!("Sueltos"; "sin grupo").to_owned(),
            String::new(),
        ));
    }
    col()
        .key("grupos")
        .role("listbox")
        .label(crate::idioma::dicho(nombre_de_grupo(clase)))
        .focus_group()
        .focus_follows()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pb(16.0)
        .gap(2.0)
        .deslizar(l)
        .children(filas)
}

fn los_archivos(s: &State, l: &Lienzo) -> El {
    let ids = std::rc::Rc::new(biblioteca::del_camino(&s.biblioteca));
    let (claves, lienzo) = (std::rc::Rc::clone(&ids), l.clone());
    let para_teclas = std::rc::Rc::clone(&ids);
    col()
        .key("archivos-columna")
        .role("listbox")
        .label(t!("Archivo"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pb(16.0)
        .focusable(true)
        .on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| tecla(s, &para_teclas, ev, tx))
        .active_descendant(s.biblioteca.abierta.clone().unwrap_or_default())
        .deslizar(l)
        .child(
            col()
                .key("archivos")
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    ids.len(),
                    l.k.text_size(FILA),
                    move |_: &State, i| format!("e:{}", claves[i]).into(),
                    move |s: &State, i| archivo(s, &lienzo, ids[i]),
                ),
        )
}

fn archivo(s: &State, l: &Lienzo, id: i64) -> El {
    let b = &s.biblioteca;
    let Some(f) = b.ficha(id) else {
        return el().h(l.k.text_size(FILA));
    };
    let clave = format!("e:{id}");
    let nombre = match (&f.l.parte, &b.camino.grupo) {
        // Dentro de su serie sobra repetirla.
        (Some(parte), Some(_)) => parte.clone(),
        _ => f.l.titulo.clone(),
    };
    let fila = fila(
        l,
        clave.clone(),
        f.l.clase.icono(),
        nombre,
        formato::tamano(f.e.tamano),
        b.abierta.as_ref() == Some(&clave) || b.elegidas.contains(&clave),
        false,
    )
    .focusable(false)
    .on_press(move |s: &mut State, tx: &mut Tx| {
        let habia_barra = al_lado::con_barra(s);
        elegir(s, id);
        al_lado::esperar(s, habia_barra, tx);
        tx.focus("archivos-columna", false);
    })
    .on_double_press(move |s: &mut State, tx: &mut Tx| acciones::abrir(s, &[id], tx))
    .on_secondary_press(move |s: &mut State, donde, tx: &mut Tx| {
        // Sobre una de las elegidas, el menú es de todas.
        let elegidos = s.biblioteca.elegidos();
        if elegidos.contains(&id) {
            acciones::abrir_menu(s, elegidos, donde, tx);
        } else {
            elegir(s, id);
            acciones::abrir_menu(s, vec![id], donde, tx);
        }
    })
    .drag_out(move |s: &State| acciones::arrastre(s, &[id]));
    let hojeo = crate::hojear::se_hojea(s, f).then_some(crate::hojear::Cual::Suyo(id));
    let fila = crate::vista::hojear::fila(s, fila, hojeo, "columnas");
    super::con_la_ola(s, l, fila, &[id], None)
}

fn elegir(s: &mut State, id: i64) {
    let clave = format!("e:{id}");
    s.biblioteca.elegidas = std::iter::once(clave.clone()).collect();
    s.biblioteca.abierta = Some(clave);
}

fn elegir_primero(s: &mut State) {
    match biblioteca::del_camino(&s.biblioteca).first() {
        Some(id) => elegir(s, *id),
        None => s.biblioteca.abierta = None,
    }
}

fn tecla(s: &mut State, ids: &[i64], ev: &KeyEvent, tx: &mut Tx) -> bool {
    use rune::Key;
    let puesta = s.biblioteca.abierta.as_ref().and_then(|c| {
        let id: i64 = c.strip_prefix("e:")?.parse().ok()?;
        ids.iter().position(|x| *x == id)
    });
    let Some(actual) = puesta else {
        return false;
    };
    if let Some(que) = acciones::de_tecla(s, ev) {
        acciones::hacer(s, &[ids[actual]], que, tx);
        return true;
    }
    let nueva = match &ev.key {
        Key::Down if ev.mods.cmd => {
            acciones::abrir(s, &[ids[actual]], tx);
            return true;
        }
        Key::Down => (actual + 1).min(ids.len() - 1),
        Key::Up => actual.saturating_sub(1),
        Key::Home => 0,
        Key::End => ids.len() - 1,
        _ => return false,
    };
    elegir(s, ids[nueva]);
    tx.scroll_into_view_in("archivos-columna", format!("e:{}", ids[nueva]));
    true
}
