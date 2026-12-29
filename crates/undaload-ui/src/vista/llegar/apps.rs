//! Quitar cualquier app, y lo que dejaron las que ya no están.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::idioma::text;
use rune::{El, TextStyle, col, el, row};
use rune_kit::{Button, ButtonVariant, TextInput};
use undaload_engines::apps::{App, Huerfano, Vista};
use undaload_engines::desinstalar::{Impedimento, Quitado, Resto};

use super::lista;
use crate::biblioteca::Clase;
use crate::formato;
use crate::icons;
use crate::llegar::apps::{self, Paso};
use crate::state::State;
use crate::vista::Lienzo;
use crate::vista::dialogos::{Partes, botones, cerrar_y_ya, con_salida, hueco, pie_de_varios};
use crate::vista::piezas::{
    DIANA, Lado, casilla, dato, de_texto, esperando, estado, grupo, peligro, principal,
};

/// La lista de las que se pueden quitar.
pub(super) fn todas(s: &State, l: &Lienzo) -> Partes {
    let a = &s.llegar.apps;
    let cuerpo = match &a.lista {
        None => esperando(l, t!("Mirando qué apps hay")),
        Some(hay) if hay.is_empty() => {
            dato(l, t!("Aquí no hay ninguna app que se pueda quitar.")).max_lines(0)
        }
        Some(hay) => {
            let buscado = formato::llano(a.filtro.text.trim());
            let suyas: Vec<El> = hay
                .iter()
                .filter(|x| buscado.is_empty() || formato::llano(&x.nombre).contains(&buscado))
                .map(|x| una(s, l, x))
                .collect();
            let ninguna = suyas.is_empty().then(|| {
                dato(
                    l,
                    t!("Ninguna se llama así. Las de Apple no salen: no se quitan desde aquí."),
                )
                .max_lines(0)
            });
            let campo = TextInput::new(&a.filtro)
                .plain()
                .label(t!("Buscar una app"))
                .placeholder(crate::vista::piezas::ayuda(t!("Buscar una app")))
                .width(None)
                .on_edit(|s: &mut State| &mut s.llegar.apps.filtro)
                .build(&l.k);
            let campo = crate::vista::campo::de_aqui(s, campo, "filtro-apps", &a.filtro, None);
            col()
                .w_full()
                .gap(12.0)
                .child(hueco(l, campo))
                .children(ninguna)
                .child(lista(l, "apps", t!("Apps que se pueden quitar"), suyas))
        }
    };
    (
        t!("Quitar una app del todo"),
        t!(
            "La app y lo que ha guardado. Se ve cada cosa antes y va a la Papelera. Las de Apple no están aquí."
        ),
        cuerpo,
        pie_de_varios(
            l,
            vec![
                Button::new(t!("Cerrar"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| s.dialogo = None)
                    .build(&l.k)
                    .key("cancelar"),
            ],
            Button::new(t!("Restos de apps que ya no están…"))
                .on_press(apps::restos)
                .build(&l.k)
                .key("ver-restos"),
        ),
    )
}

/// El icono de una app; si no se tiene, el de cualquier programa.
pub(in crate::vista) fn icono(s: &State, l: &Lienzo, app: Option<&Path>, lado: f32) -> El {
    match app.and_then(|a| s.llegar.iconos.de(a)) {
        Some(suyo) => el()
            .size(lado, lado)
            .a11y_hidden()
            .pixels_fit(suyo.pixels(), rune::SurfaceFit::Fit),
        None => el().size(lado, lado).center().a11y_hidden().child(
            rune::icon(Clase::Programas.icono(), (lado * 0.62).round()).color(l.tk.tinta[2]),
        ),
    }
}

fn una(s: &State, l: &Lienzo, a: &App) -> El {
    let suya = a.clone();
    let version = a
        .version
        .clone()
        .unwrap_or_else(|| t!("Sin versión").to_owned());
    let ocupa = s.llegar.apps.ocupan.get(&a.ruta);
    row()
        .key(format!("app-{}", a.ruta.display()))
        .role("listitem")
        .w_full()
        .min_h(l.fila(48.0))
        .py(l.aire(4.0))
        .pr(8.0)
        .gap(12.0)
        .items_center()
        .child(icono(s, l, Some(&a.ruta), 28.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(a.nombre.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(dato(l, version).truncate()),
        )
        .children(ocupa.map(|b| {
            dato(l, formato::tamano(*b))
                .font_features([(*b"tnum", 1)])
                .shrink_by(0.0)
        }))
        .child(
            Button::new(t!("Quitar…"))
                .control_size(rune_kit::ControlSize::Small)
                .on_press(move |s: &mut State| apps::preguntar(s, suya.clone()))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Quitar {}", a.nombre)))
                .key(format!("quitar-app-{}", a.ruta.display())),
        )
}

/// Una: qué se va con ella y qué se queda.
pub(super) fn quitar(s: &State, l: &Lienzo) -> Partes {
    let a = &s.llegar.apps;
    let nombre = a
        .cual
        .as_ref()
        .map(|c| c.nombre.as_str())
        .unwrap_or_default();
    match &a.paso {
        Paso::Mirando => (
            t!("Quitar una app"),
            t!("Se busca lo que ha guardado con su nombre exacto."),
            col()
                .w_full()
                .gap(12.0)
                .child(titulo(l, nombre))
                .child(esperando(l, t!("Mirando qué hay suyo"))),
            botones(l, None),
        ),
        Paso::Quitando => (
            t!("Quitando"),
            t!("Va a la Papelera."),
            esperando(l, t!("Ya casi está")),
            el(),
        ),
        Paso::Lista(v) => preguntar(s, l, v),
        Paso::Hecha(fin) => hecha(l, nombre, fin),
        Paso::Impedida(e) => {
            let otra = a.cual.clone().filter(|_| *e == Impedimento::Abierto);
            (
                t!("No se puede quitar ahora"),
                t!("Todo sigue como estaba."),
                col()
                    .w_full()
                    .gap(12.0)
                    .child(titulo(l, nombre))
                    .child(estado(l, &icons::ALERTA, apps::explicar(e), l.tk.warn)),
                con_salida(
                    l,
                    t!("Cerrar"),
                    otra.map(|app| {
                        Button::new(t!("Ya la he cerrado"))
                            .skin(principal(&l.k, &l.tk))
                            .on_press(move |s: &mut State| apps::preguntar(s, app.clone()))
                            .build(&l.k)
                            .key("otra-vez")
                    }),
                ),
            )
        }
    }
}

fn titulo(l: &Lienzo, nombre: &str) -> El {
    text(nombre.to_owned())
        .font(l.k.text(TextStyle::new(14.0, 600.0)))
        .color(l.tk.tinta[0])
        .wrap_anywhere()
        .max_lines(2)
}

/// De qué app se trata: su icono, cómo se llama y lo que ocupa.
pub(in crate::vista) fn cabeza(
    s: &State,
    l: &Lienzo,
    ruta: &Path,
    nombre: &str,
    ocupa: Option<u64>,
) -> El {
    row()
        .w_full()
        .gap(14.0)
        .items_center()
        .child(icono(s, l, Some(ruta), 40.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(titulo(l, nombre))
                .children(ocupa.map(|b| dato(l, formato::tamano(b))))
                .children(s.llegar.apps.con_rutas.then(|| donde(l, ruta))),
        )
}

/// Las rutas no ayudan a decidir, y son lo que más ocupa: se ven si se piden.
pub(in crate::vista) fn donde_esta(s: &State, l: &Lienzo) -> El {
    let con_rutas = s.llegar.apps.con_rutas;
    let boton = de_texto(
        l,
        if con_rutas {
            t!("Ocultar dónde está")
        } else {
            t!("Dónde está")
        },
        Lado::Izquierdo,
        |b| b.on_press(|s: &mut State| s.llegar.apps.con_rutas = !s.llegar.apps.con_rutas),
    );
    // En su renglón: si no, se estira a todo el ancho y se centra.
    row().child(boton.key("donde-esta"))
}

/// Lo que ha guardado, cada cosa con su casilla.
pub(in crate::vista) fn lo_suyo(
    s: &State,
    l: &Lienzo,
    restos: &[Resto],
    elegidos: &BTreeSet<PathBuf>,
    alternar: fn(&mut State, PathBuf),
) -> El {
    col()
        .w_full()
        .gap(8.0)
        .children(restos.iter().map(|r| resto(s, l, r, elegidos, alternar)))
}

/// Algo suyo, con su casilla: qué es, cuánto ocupa y, si se pide, dónde está.
fn resto(
    s: &State,
    l: &Lienzo,
    r: &Resto,
    elegidos: &BTreeSet<PathBuf>,
    alternar: fn(&mut State, PathBuf),
) -> El {
    let puesto = elegidos.contains(&r.ruta);
    let que = match r.ocupa {
        Some(bytes) => format!("{} · {}", r.que, formato::tamano(bytes)),
        None => r.que.to_owned(),
    };
    let ruta = r.ruta.clone();
    col()
        .key(format!("resto-{}", r.ruta.display()))
        .w_full()
        .gap(1.0)
        .py(3.0)
        .child(
            casilla(puesto, &que)
                .on_toggle(move |s: &mut State| alternar(s, ruta.clone()))
                .build(&l.k)
                .min_h(DIANA)
                .key(format!("elegir-{}", r.ruta.display())),
        )
        .children(s.llegar.apps.con_rutas.then(|| donde(l, &r.ruta).pl(26.0)))
}

fn donde(l: &Lienzo, ruta: &Path) -> El {
    text(formato::partible(&formato::ruta_visible(ruta)))
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[2])
        .wrap_anywhere()
}

/// Lo que se llama igual y puede ser de otra: se dice y no se toca.
pub(in crate::vista) fn dudosos(s: &State, l: &Lienzo, cuales: &[PathBuf]) -> El {
    let dicho = t!("Se llama igual, pero puede ser de otra app: no se toca.");
    con_rutas(s, l, dicho, "dudosos", cuales)
}

/// Lo que se queda y por qué. Dónde está cada cosa, si se pide.
fn con_rutas(s: &State, l: &Lienzo, titulo: &str, clave: &'static str, cuales: &[PathBuf]) -> El {
    let se_ven = if s.llegar.apps.con_rutas { cuales } else { &[] };
    let nombres: Vec<String> = cuales
        .iter()
        .filter_map(|r| r.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .collect();
    col()
        .key(clave)
        .w_full()
        .gap(3.0)
        .child(dato(l, titulo.to_owned()).max_lines(0))
        .children(se_ven.is_empty().then(|| {
            text(formato::partible(&nombres.join(", ")))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[2])
                .wrap_anywhere()
        }))
        .children(se_ven.iter().map(|r| donde(l, r)))
}

fn rutas(l: &Lienzo, titulo: &str, clave: &'static str, cuales: &[PathBuf]) -> Option<El> {
    (!cuales.is_empty()).then(|| {
        col()
            .key(clave)
            .w_full()
            .gap(4.0)
            .child(dato(l, titulo.to_owned()).max_lines(0))
            .children(cuales.iter().map(|r| donde(l, r)))
    })
}

fn preguntar(s: &State, l: &Lienzo, v: &Vista) -> Partes {
    let version = v.app.version.as_deref().unwrap_or_default();
    let mut cuerpo = col()
        .key("lo-que-se-va")
        .w_full()
        .max_h((l.alto - 260.0).clamp(200.0, 460.0))
        .gap(12.0)
        .scroll(rune::ScrollSpec::default())
        .child(cabeza(
            s,
            l,
            &v.app.ruta,
            format!("{} {version}", v.app.nombre).trim(),
            Some(v.ocupa),
        ));
    if let Some(otra) = &v.otra_igual {
        cuerpo = cuerpo.child(
            dato(
                l,
                tf!(
                    "Hay otra copia en {}: lo que ha guardado se queda, porque es de las dos.",
                    formato::ruta_visible(otra)
                ),
            )
            .max_lines(0),
        );
    } else if v.restos.is_empty() {
        cuerpo = cuerpo
            .child(dato(l, t!("No ha guardado nada con su nombre en tu carpeta.")).max_lines(0));
    } else {
        cuerpo = cuerpo
            .child(
                dato(
                    l,
                    t!("También a la Papelera. Quita la marca a lo que quieras conservar:"),
                )
                .max_lines(0),
            )
            .child(lo_suyo(
                s,
                l,
                &v.restos,
                &s.llegar.apps.elegidos,
                apps::alternar,
            ));
    }
    cuerpo = cuerpo
        .children((!v.con_contrasena.is_empty()).then(|| {
            con_rutas(
                s,
                l,
                t!("Se queda, porque macOS pide la contraseña para tocarlo:"),
                "con-contrasena",
                &v.con_contrasena,
            )
        }))
        .children((!v.dudosos.is_empty()).then(|| dudosos(s, l, &v.dudosos)))
        .child(donde_esta(s, l));
    (
        t!("¿Quitar esta app?"),
        t!("Va a la Papelera: hasta que la vacíes, puedes recuperarlo todo."),
        cuerpo,
        botones(
            l,
            Button::new(t!("Mover a la Papelera"))
                .skin(peligro(&l.k))
                .on_press(apps::quitar_ya)
                .build(&l.k)
                .key("quitar-app"),
        ),
    )
}

fn hecha(l: &Lienzo, nombre: &str, fin: &Quitado) -> Partes {
    let cuerpo = col()
        .w_full()
        .gap(12.0)
        .child(estado(
            l,
            &icons::HECHO,
            tf!("{nombre} está en la Papelera"),
            l.tk.ok,
        ))
        .children(rutas(
            l,
            t!("macOS no ha dejado mover esto. Puedes hacerlo tú desde el Finder:"),
            "no-se-ha-podido",
            &fin.fallos,
        ))
        .children(rutas(l, t!("Se queda en tu Mac:"), "se-queda", &fin.quedan));
    (
        t!("App quitada"),
        t!("Si te arrepientes: en la Biblioteca, «Papelera»."),
        cuerpo,
        cerrar_y_ya(l),
    )
}

/// Lo que dejaron las que ya no están.
pub(super) fn restos(s: &State, l: &Lienzo) -> Partes {
    let a = &s.llegar.apps;
    let cuerpo = match &a.huerfanos {
        None => esperando(l, t!("Buscando restos de apps que ya no están")),
        Some(hay) if hay.is_empty() => dato(
            l,
            t!("No hay restos claros. Si algo podría ser de otra app, no se propone."),
        )
        .max_lines(0),
        Some(hay) => col()
            .w_full()
            .gap(8.0)
            .child(lista(
                l,
                "restos",
                t!("Restos de apps que ya no están"),
                hay.iter().map(|h| de_una(s, l, h)),
            ))
            .child(donde_esta(s, l)),
    };
    let suman: u64 = a
        .huerfanos
        .iter()
        .flatten()
        .flat_map(|h| &h.restos)
        .filter(|r| a.elegidos.contains(&r.ruta))
        .filter_map(|r| r.ocupa)
        .sum();
    let rotulo = if suman == 0 {
        t!("Mover a la Papelera").to_owned()
    } else {
        tf!("Mover {} a la Papelera", formato::tamano(suman))
    };
    (
        t!("Restos de apps que ya no están"),
        t!(
            "Solo lo que casi seguro no usa nadie: su app no está en ningún sitio y no cambia desde hace dos meses."
        ),
        cuerpo,
        con_salida(
            l,
            t!("Cerrar"),
            a.huerfanos
                .as_ref()
                .is_some_and(|h| !h.is_empty())
                .then(|| {
                    Button::new(crate::idioma::dicho(rotulo))
                        .skin(peligro(&l.k))
                        .disabled(a.elegidos.is_empty() || a.quitando_restos)
                        .on_press(apps::quitar_restos)
                        .build(&l.k)
                        .key("quitar-restos")
                }),
        ),
    )
}

fn de_una(s: &State, l: &Lienzo, h: &Huerfano) -> El {
    let todos = h
        .restos
        .iter()
        .all(|r| s.llegar.apps.elegidos.contains(&r.ruta));
    let cuando = h
        .ultima
        .and_then(|u| u.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| formato::fecha(i64::try_from(d.as_secs()).unwrap_or(0)));
    let id = h.id.clone();
    let nombre = nombre_de_su_id(&h.id);
    let con_rutas = s.llegar.apps.con_rutas;
    let que = h.restos.iter().map(|r| match r.ocupa {
        Some(b) => format!("{} · {}", r.que, formato::tamano(b)),
        None => r.que.to_owned(),
    });
    col()
        .key(format!("huerfano-{}", h.id))
        .role("listitem")
        .w_full()
        .py(8.0)
        .gap(4.0)
        .child(
            row().w_full().gap(10.0).items_center().child(
                casilla(todos, nombre)
                    .on_toggle(move |s: &mut State| apps::alternar_huerfano(s, &id))
                    .build(&l.k)
                    .min_h(DIANA)
                    .key(format!("huerfano-todo-{}", h.id))
                    .grow(1.0)
                    .min_w(0.0),
            ),
        )
        .children(cuando.map(|c| dato(l, tf!("Sin cambios desde el {c}")).pl(26.0)))
        // Cada cosa en su renglón; dónde está, si se pide, como al quitar una app.
        .children(con_rutas.then(|| dato(l, h.id.clone()).pl(26.0)))
        .child(
            col()
                .w_full()
                .pl(26.0)
                .children(que.zip(&h.restos).map(|(que, r)| {
                    col()
                        .w_full()
                        .py(2.0)
                        .child(dato(l, que))
                        .children(con_rutas.then(|| donde(l, &r.ruta)))
                })),
        )
}

/// «net.vieja.editor» → «Editor»: su app ya no está, y es lo único que queda de cómo se llamaba.
fn nombre_de_su_id(id: &str) -> String {
    /// Lo que se añade a la de verdad, y no dice de qué app es.
    const DE_MAS: [&str; 6] = ["app", "mac", "macos", "osx", "desktop", "client"];
    let partes: Vec<&str> = id.split('.').filter(|p| !p.is_empty()).collect();
    let suya = partes
        .iter()
        .rev()
        .find(|p| !DE_MAS.contains(&p.to_lowercase().as_str()));
    formato::mayuscula(suya.copied().unwrap_or(id))
}

/// La línea de Biblioteca › Espacio que lleva hasta aquí.
pub(in crate::vista) fn en_espacio(l: &Lienzo) -> El {
    col()
        .w_full()
        .gap(10.0)
        .child(grupo(l, t!("Fuera de la Biblioteca")))
        .child(
            dato(
                l,
                t!("Lo que dejaron las apps que ya quitaste, y quitar otras con todo lo suyo."),
            )
            .max_lines(0),
        )
        .child(
            row()
                .gap(8.0)
                .flex_wrap()
                .child(
                    Button::new(t!("Restos de apps…"))
                        .on_press(apps::restos)
                        .build(&l.k)
                        .label(t!("Buscar restos de apps que ya no están"))
                        .key("restos-de-apps"),
                )
                .child(
                    Button::new(t!("Quitar una app…"))
                        .on_press(apps::abrir)
                        .build(&l.k)
                        .key("quitar-una-app"),
                ),
        )
}
