//! La Biblioteca en el lateral: sus apartados, los favoritos y las colecciones, solo los que tienen algo; con poca
//! cosa dentro es una sola fila. La Papelera va aparte, siempre. En estrecho, los mismos en una tira.

use std::path::PathBuf;

use crate::idioma::text;
use rune::{El, KeyEvent, Tx, col, el, icon, row};
use rune_kit::{ControlSize, IconButton, IconButtonVariant};

use super::suave;
use crate::biblioteca::acciones::{self, Cuadro};
use crate::biblioteca::{self, Clase, Sitio};
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::state::{Pantalla, State};
use crate::vista::piezas::Dice as _;
use crate::vista::piezas::{Desliza, del_lateral, margen, pestana};
use crate::vista::{Lienzo, Turno, por_turnos};

/// Una clase que se lleva a otro puesto.
#[derive(Clone, Copy)]
struct Llevada(Clase);

/// Lo que cuelga de la fila «Biblioteca».
fn lateral(s: &State, l: &Lienzo) -> Vec<El> {
    let b = &s.biblioteca;
    let quieto = crate::vista::marco::de_una_vez(s);
    let gustos = &s.preferencias.biblioteca;
    let mut filas = Vec::new();
    if gustos.desplegada {
        if s.preferencias.semana {
            let nombre = t!("La semana").to_owned();
            let icono = &icons::RELOJ;
            filas.push(apartado(s, l, Sitio::Semana, nombre, icono, None, true));
        }
        for c in gustos.clases() {
            let Some((n, _)) = b.cuentas.clases.get(&c) else {
                continue;
            };
            if gustos.ocultas.contains(c.id()) {
                continue;
            }
            filas.push(clase(s, l, c, *n));
        }
    }
    if b.cuentas.favoritos > 0 {
        filas.push(apartado(
            s,
            l,
            Sitio::Favoritos,
            t!("Favoritos").to_owned(),
            &icons::FAVORITO,
            Some(b.cuentas.favoritos),
            false,
        ));
    }
    if b.cuentas.adultos > 0 && !crate::adultos::apagado(s) {
        filas.push(apartado(
            s,
            l,
            Sitio::Adultos,
            t!("Adultos").to_owned(),
            &icons::ADULTOS,
            // Tapado, ni cuántos.
            crate::candado::se_ensena(s, || true).then_some(b.cuentas.adultos),
            false,
        ));
    }
    if !b.colecciones.is_empty() || gustos.desplegada && b.cuentas.todo > 0 {
        filas.extend(colecciones(s, l));
    }
    if gustos.desplegada && b.cuentas.todo > 0 {
        filas.push(apartado(
            s,
            l,
            Sitio::Espacio,
            t!("Espacio"; "en el disco").to_owned(),
            &icons::COPIAR,
            None,
            false,
        ));
    }
    filas
        .into_iter()
        .map(|f| por_turnos(f, Turno::Aparta, quieto))
        .collect()
}

/// La Papelera, en la parte del lateral que no se desplaza: es donde se busca lo que se acaba de tirar, y ahí se ve siempre,
/// vacía o no y esté como esté la Biblioteca.
pub(in crate::vista) fn papelera(s: &State, l: &Lienzo) -> El {
    apartado(
        s,
        l,
        Sitio::Papelera,
        t!("Papelera").to_owned(),
        &icons::PAPELERA,
        Some(s.biblioteca.papelera.len()).filter(|n| *n > 0),
        false,
    )
    .h(l.fila(32.0))
}

fn elegido(s: &State, sitio: &Sitio) -> bool {
    s.pantalla == Pantalla::Biblioteca && s.biblioteca.sitio == *sitio
}

fn clave(sitio: &Sitio) -> String {
    format!("sitio-{}", sitio.id())
}

/// Una fila. La de una clase o una colección va metida, colgando de la suya.
fn apartado(
    s: &State,
    l: &Lienzo,
    sitio: Sitio,
    nombre: String,
    icono: &'static rune::Icon,
    cuantos: Option<usize>,
    metida: bool,
) -> El {
    let puesto = elegido(s, &sitio);
    let clave = clave(&sitio);
    let encima = s.biblioteca.soltando_en.as_ref() == Some(&clave);
    let tinta = if puesto {
        l.tk.tinta[0]
    } else {
        l.tk.tinta_ventana()
    };
    let dicho = match cuantos {
        Some(n) => format!("{nombre}, {}", formato::cantidad(n as u64)),
        None => nombre.clone(),
    };
    let (ir, suelta, sobre) = (sitio.clone(), sitio.clone(), clave.clone());
    let mut fila = row()
        .key(clave)
        .role("button")
        .label(crate::idioma::dicho(dicho))
        .on_secondary_press(menus::al_pulsar(Sobre::Sitio(
            sitio.clone(),
            nombre.clone(),
        )))
        .w_full()
        .h(l.k.text_size(if metida { 27.0 } else { 30.0 }))
        .pl(if metida { 32.0 } else { 10.0 })
        .pr(10.0)
        .gap(10.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .press_scale(0.98)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            let con_el_raton = !tx.by_keys();
            crate::donde::pulsar_apartado(s, ir.clone(), con_el_raton, tx);
        });
    if encima {
        fila = fila.fill(suave(l)).border(1.0, l.tk.accent);
    } else if puesto {
        fila = fila
            .fill(l.tk.sel_bg())
            .border(1.0, l.tk.line[0])
            .current(rune::Current::Page);
    } else {
        fila = fila.hover_fill(l.tk.fill[1]);
    }
    // A una clase o al espacio no se lleva nada: lo que es cada cosa no lo decide nadie.
    if matches!(
        sitio,
        Sitio::Favoritos | Sitio::Coleccion(_) | Sitio::Adultos | Sitio::Papelera
    ) {
        fila = fila
            .on_drop_hover(move |s: &mut State, dentro: bool, _: &mut Tx| {
                s.biblioteca.soltando_en = dentro.then(|| sobre.clone());
            })
            .on_drop_files(move |s: &mut State, rutas: &[PathBuf], tx: &mut Tx| {
                acciones::soltar_en(s, &suelta, rutas, tx);
                s.arrastrando = false;
            });
    }
    fila.child(icon(icono, if metida { 15.0 } else { 18.0 }).color(tinta))
        .child(
            text(nombre)
                .font(if metida { l.k.ty.text_small } else { l.k.ty.ui })
                .color(tinta)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .children(cuantos.map(|n| {
            text(formato::cantidad(n as u64))
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta_ventana())
                .opacity(l.tk.velo(0.8))
        }))
}

fn clase(s: &State, l: &Lienzo, c: Clase, n: usize) -> El {
    apartado(
        s,
        l,
        Sitio::Clase(c),
        c.titulo().to_owned(),
        c.icono(),
        Some(n),
        true,
    )
    // Se reordena arrastrando y, sin ratón, con ⌥↑ y ⌥↓ o desde su menú.
    .drag_payload(Llevada(c))
    .accepts_payload(|_: &State, que| que.downcast_ref::<Llevada>().is_some())
    .on_payload_drop_as(move |s: &mut State, que: &Llevada, _, _: &mut Tx| {
        delante_de(s, que.0, c);
    })
    .on_key(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
        let pasos = match ev.key {
            rune::Key::Up if ev.mods.alt => -1,
            rune::Key::Down if ev.mods.alt => 1,
            _ => return false,
        };
        mover(s, c, pasos);
        true
    })
    .on_secondary_press(menus::al_pulsar(Sobre::Clase(c)))
}

/// Los que se ven, en su orden.
pub(crate) fn a_la_vista(s: &State) -> Vec<Clase> {
    let g = &s.preferencias.biblioteca;
    g.clases()
        .into_iter()
        .filter(|c| s.biblioteca.cuentas.clases.contains_key(c) && !g.ocultas.contains(c.id()))
        .collect()
}

pub(crate) fn mover(s: &mut State, c: Clase, pasos: isize) {
    let vistas = a_la_vista(s);
    let Some(i) = vistas.iter().position(|x| *x == c) else {
        return;
    };
    let j = i.saturating_add_signed(pasos).min(vistas.len() - 1);
    if i != j {
        delante_de(s, c, vistas[j]);
    }
}

/// Pone `c` en el puesto de `otra`: detrás si venía de arriba, delante si venía de abajo.
fn delante_de(s: &mut State, c: Clase, otra: Clase) {
    let mut todas = s.preferencias.biblioteca.clases();
    let (Some(i), Some(j)) = (
        todas.iter().position(|x| *x == c),
        todas.iter().position(|x| *x == otra),
    ) else {
        return;
    };
    let suya = todas.remove(i);
    todas.insert(j, suya);
    biblioteca::gustar(s, |g| {
        g.puestos = todas.iter().map(|c| c.id().to_owned()).collect();
    });
}

fn colecciones(s: &State, l: &Lienzo) -> Vec<El> {
    let nueva = IconButton::new(&icons::MAS)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .dice(t!("Nueva colección"))
        .on_press(|s: &mut State| {
            acciones::cuadro(
                s,
                Cuadro::NombreDeColeccion {
                    id: None,
                    texto: rune::TextEdit::new(""),
                },
            );
        })
        .build(&l.k)
        .key("nueva-coleccion");
    let nueva = del_lateral(nueva);
    let mut filas = vec![
        row()
            .key("colecciones")
            .w_full()
            .h(l.k.text_size(28.0))
            .pl(10.0)
            .pr(4.0)
            .gap(10.0)
            .items_center()
            .child(icon(&icons::COLECCION, 18.0).color(l.tk.tinta_ventana()))
            .child(
                text(t!("Colecciones"))
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta_ventana())
                    .grow(1.0),
            )
            .child(nueva),
    ];
    filas.extend(s.biblioteca.colecciones.iter().map(|c| {
        let id = c.id;
        apartado(
            s,
            l,
            Sitio::Coleccion(id),
            c.nombre.clone(),
            &icons::COLECCION,
            Some(biblioteca::a_la_vista_en(&s.biblioteca, c)),
            true,
        )
    }));
    filas
}

/// ¿Es la fila «Biblioteca» la que se está viendo? También si lo elegido es un apartado que no está a la vista.
pub(in crate::vista) fn es_la_fila(s: &State) -> bool {
    let g = &s.preferencias.biblioteca;
    s.pantalla == Pantalla::Biblioteca
        && match &s.biblioteca.sitio {
            Sitio::Todo | Sitio::Compras => true,
            Sitio::Clase(c) => !g.desplegada || g.ocultas.contains(c.id()),
            Sitio::Espacio => !g.desplegada,
            Sitio::Semana => !g.desplegada || !s.preferencias.semana,
            Sitio::Favoritos => s.biblioteca.cuentas.favoritos == 0,
            Sitio::Adultos => s.biblioteca.cuentas.adultos == 0,
            Sitio::Coleccion(_) | Sitio::Papelera => false,
        }
}

/// La punta que abre y cierra los apartados.
fn punta(s: &State, l: &Lienzo) -> El {
    let abierta = s.preferencias.biblioteca.desplegada;
    el().key("plegar-biblioteca")
        .role("button")
        .label(crate::idioma::dicho(if abierta {
            t!("Plegar la Biblioteca")
        } else {
            t!("Desplegar la Biblioteca")
        }))
        .expanded(abierta)
        .w(24.0)
        .h(24.0)
        .center()
        .radius(l.tk.r_chip)
        .hover_fill(l.tk.fill[1])
        .on_press(|s: &mut State| biblioteca::gustar(s, |g| g.desplegada = !g.desplegada))
        .child(
            icon(&icons::DESPLEGAR, 12.0)
                .color(l.tk.tinta_ventana())
                .rotate(if abierta {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                }),
        )
}

/// En estrecho no hay lateral: los apartados van en una tira que se desliza.
pub(in crate::vista) fn tira(s: &State, l: &Lienzo) -> El {
    let b = &s.biblioteca;
    let mut sitios = vec![(Sitio::Todo, t!("Todo").to_owned())];
    if s.preferencias.semana {
        sitios.push((Sitio::Semana, t!("La semana").to_owned()));
    }
    sitios.extend(
        a_la_vista(s)
            .into_iter()
            .map(|c| (Sitio::Clase(c), c.titulo().to_owned())),
    );
    if b.cuentas.favoritos > 0 {
        sitios.push((Sitio::Favoritos, t!("Favoritos").to_owned()));
    }
    if b.cuentas.adultos > 0 && !crate::adultos::apagado(s) {
        sitios.push((Sitio::Adultos, t!("Adultos").to_owned()));
    }
    sitios.extend(
        b.colecciones
            .iter()
            .map(|c| (Sitio::Coleccion(c.id), c.nombre.clone())),
    );
    // Hasta que se lee la Biblioteca solo está «Todo», y una tira estira a lo ancho lo que lleva solo.
    let sola = !b.cargada;
    if crate::compras::hay(s) || b.sitio == Sitio::Compras {
        sitios.push((Sitio::Compras, t!("Tus compras").to_owned()));
    }
    if b.cuentas.todo > 0 {
        sitios.push((Sitio::Espacio, t!("Espacio"; "en el disco").to_owned()));
    }
    sitios.push((Sitio::Papelera, t!("Papelera").to_owned()));
    row()
        .key("tira-biblioteca")
        .role("group")
        .label(t!("Apartados de la Biblioteca"))
        .w_full()
        .px(margen(l))
        .pb(8.0)
        .gap(6.0)
        .deslizar_de_lado()
        .children(sitios.into_iter().map(|(sitio, nombre)| {
            let puesto = b.sitio == sitio;
            pestana(l, &nombre, puesto)
                .label(crate::idioma::dicho(tf!("Ir a {nombre}")))
                .key(format!("tira-{}", clave(&sitio)))
                .h(36.0)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    let con_el_raton = !tx.by_keys();
                    crate::donde::pulsar_apartado(s, sitio.clone(), con_el_raton, tx);
                })
        }))
        .children(sola.then(el))
}

/// En estrecho la tira se desliza: el apartado en el que se está no puede quedar fuera. Dice si ha cambiado.
pub(crate) fn ensenar_apartado(s: &mut State, tx: &mut Tx) -> bool {
    let puesto = (s.pantalla == Pantalla::Biblioteca).then(|| s.biblioteca.sitio.clone());
    if s.biblioteca.apartado_ensenado == puesto {
        return false;
    }
    if let Some(sitio) = &puesto {
        tx.scroll_into_view_in("tira-biblioteca", format!("tira-{}", clave(sitio)));
    }
    s.biblioteca.apartado_ensenado = puesto;
    true
}

/// La fila «Biblioteca» con la punta que abre sus apartados, encima y no dentro: son dos botones.
pub(in crate::vista) fn con_punta(s: &State, l: &Lienzo, fila: El) -> El {
    let hay = s.biblioteca.cuentas.todo > 0;
    col()
        .key("fila-biblioteca")
        .w_full()
        .shrink()
        .child(fila)
        .children(hay.then(|| punta(s, l).pin(None, Some(4.0), Some(6.0), None)))
}

/// Los apartados, si hay alguno a la vista.
pub(in crate::vista) fn apartados(s: &State, l: &Lienzo) -> Option<El> {
    let filas = lateral(s, l);
    (!filas.is_empty()).then(|| {
        col()
            .key("bloque-biblioteca")
            .role("group")
            .label(t!("Apartados de la Biblioteca"))
            .w_full()
            .gap(1.0)
            .children(filas)
    })
}
