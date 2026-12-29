//! El cuadro para desinstalar Undaload: lo que hay, lo que ocupa y lo que se queda.

use crate::errores::Sujeto;
use crate::idioma::text;
use rune::{Align, El, ScrollSpec, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant};

use undaload_engines::fallos::HaFallado as _;

use super::Lienzo;
use super::dialogos::{Partes, botones};
use super::piezas::{DIANA, casilla, dato, esperando, estado, peligro, principal};
use crate::despedida::{self, Fin, Paso, Vista};
use crate::formato;
use crate::icons;
use crate::state::{Dialogo, State, Tono};

textos! { const TITULO: &str = t!("Desinstalar Undaload"); }

pub(super) fn partes(l: &Lienzo, con_lo_bajado: bool, paso: &Paso) -> Partes {
    match paso {
        Paso::Mirando => (
            *TITULO,
            t!("Aún no se ha tocado nada."),
            esperando(l, t!("Contando lo que ocupa")),
            botones(l, el()),
        ),
        Paso::Lista(vista) => preguntar(l, con_lo_bajado, vista),
        Paso::DelRouter(_) => (
            *TITULO,
            t!("Tarda menos de un minuto."),
            esperando(
                l,
                t!("Quitando de tu router los puertos que abrió Undaload"),
            ),
            el(),
        ),
        Paso::Quitando => (
            *TITULO,
            t!("Tarda unos segundos."),
            esperando(
                l,
                t!("Cerrando lo que estaba en marcha y llevándolo a la Papelera"),
            ),
            el(),
        ),
        Paso::Hecha(fin) => hecha(l, fin),
    }
}

fn parrafo(l: &Lienzo, que: impl Into<String>) -> El {
    text(que.into())
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[1])
        .wrap()
}

fn fila(l: &Lienzo, que: &str, ocupa: u64) -> El {
    let ocupa = formato::tamano(ocupa);
    row()
        .key(format!("se-va-{que}"))
        .role("listitem")
        .label(crate::idioma::dicho(format!("{que}: {ocupa}")))
        .w_full()
        .gap(12.0)
        .items_start()
        .child(
            text(que.to_owned())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            text(ocupa)
                .font(l.k.ty.ui)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[1])
                .align(Align::End),
        )
}

fn preguntar(l: &Lienzo, con_lo_bajado: bool, v: &Vista) -> Partes {
    let total: u64 = v.hay.piezas.iter().map(|p| p.ocupa).sum();
    let mut cuerpo = col()
        .key("despedida")
        .w_full()
        .max_h((l.alto - 250.0).max(200.0))
        .gap(12.0)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(44.0)
        .child(
            col()
                .key("lo-que-se-va")
                .role("list")
                .label(t!("Lo que se va a la Papelera"))
                .w_full()
                .gap(6.0)
                .children(v.hay.piezas.iter().map(|p| fila(l, p.que, p.ocupa))),
        )
        .child(parrafo(
            l,
            tf!(
                "Son {}. Hasta que vacíes la Papelera siguen ocupando, y puedes recuperarlos.",
                formato::tamano(total)
            ),
        ))
        .child(parrafo(
            l,
            t!("Las claves del Llavero se borran, y esas no vuelven: tus cuentas, tus invitaciones y las \
             contraseñas de comprimidos."),
        ));
    if !v.navegadores.is_empty() {
        cuerpo = cuerpo.child(parrafo(
            l,
            tf!(
                "En {} deja de funcionar la extensión. Quítala tú después, en su página de extensiones.",
                formato::enumerar(&v.navegadores)
            ),
        ));
    }
    let cuantos = v.bajado.len();
    if cuantos > 0 {
        cuerpo = cuerpo.child(
            casilla(con_lo_bajado, t!("Llevar también lo que has descargado"))
                .description(format!(
                    "{} · {}",
                    match cuantos {
                        1 => t!("1 cosa").to_owned(),
                        n => tf!("{} cosas", formato::cantidad(n as u64)),
                    },
                    formato::tamano(v.ocupa_lo_bajado)
                ))
                .on_toggle(|s: &mut State| {
                    if let Some(Dialogo::Despedida { con_lo_bajado, .. }) = &mut s.dialogo {
                        *con_lo_bajado = !*con_lo_bajado;
                    }
                })
                .build(&l.k)
                .min_h(DIANA)
                .key("con-lo-bajado"),
        );
    }
    cuerpo = cuerpo.child(parrafo(
        l,
        if con_lo_bajado {
            t!("Se quedan lo que compartes tuyo y los programas que instalaste.")
        } else {
            t!("Se quedan lo que has descargado, lo que compartes tuyo y los programas que instalaste. Lo que está a medio \
             descargar ya no se podrá terminar.")
        },
    ));
    if !v.hay.aparte.is_empty() {
        let rutas: Vec<String> = v
            .hay
            .aparte
            .iter()
            .map(|r| formato::ruta_visible(r))
            .collect();
        cuerpo = cuerpo.child(parrafo(
            l,
            tf!(
                "Esto lo guarda macOS aparte y no se toca: {}",
                formato::partible(&rutas.join(", "))
            ),
        ));
    }
    (
        *TITULO,
        t!("Todo esto va a la Papelera y Undaload se cierra."),
        cuerpo,
        botones(
            l,
            Button::new(t!("Desinstalar"))
                .skin(peligro(&l.k))
                .on_press(despedida::quitar_ya)
                .build(&l.k)
                .key("desinstalar-ya"),
        ),
    )
}

fn hecha(l: &Lienzo, fin: &Fin) -> Partes {
    let mut cuerpo = col().w_full().gap(12.0);
    if fin.fallos.is_empty() {
        cuerpo = cuerpo.child(parrafo(
            l,
            t!(
                "Vacíala cuando quieras liberar lo que ocupaba. Hasta entonces la puedes recuperar."
            ),
        ));
    } else {
        cuerpo = cuerpo
            .child(estado(
                l,
                &icons::ALERTA,
                t!("macOS no ha dejado mover esto. Arrástralo tú a la Papelera:"),
                l.tk.warn,
            ))
            .child(
                col()
                    .key("no-se-ha-podido")
                    .w_full()
                    .max_h(180.0)
                    .gap(6.0)
                    .scroll(ScrollSpec::default())
                    .children(fin.fallos.iter().map(|r| {
                        dato(l, formato::partible(&formato::ruta_visible(r))).wrap_anywhere()
                    })),
            );
    }
    if !fin.claves.is_empty() {
        let cuales: Vec<String> = fin.claves.iter().map(|c| tf!("«{c}»")).collect();
        let cuales: Vec<&str> = cuales.iter().map(String::as_str).collect();
        cuerpo = cuerpo.child(estado(
            l,
            &icons::ALERTA,
            tf!(
                "Quedan claves en el Llavero. En Acceso a Llaveros, busca {}",
                formato::enumerar(&cuales)
            ),
            l.tk.warn,
        ));
    }
    if !fin.en_el_router.is_empty() {
        cuerpo = cuerpo.child(estado(
            l,
            &icons::ALERTA,
            tf!(
                "Siguen abiertos en tu router: {}. Quítalos en su página; sus reglas se llaman Undaload",
                fin.en_el_router
            ),
            l.tk.warn,
        ));
    }
    if !fin.navegadores.is_empty() {
        cuerpo = cuerpo.child(parrafo(
            l,
            tf!(
                "Falta quitar la extensión en {}: está en su página de extensiones.",
                formato::enumerar(&fin.navegadores)
            ),
        ));
    }
    if !fin.con_lo_bajado {
        cuerpo = cuerpo.child(parrafo(l, t!("Lo que has descargado sigue en su carpeta.")));
    }
    let primero = fin.fallos.first().cloned();
    let pie = super::dialogos::pie(
        l,
        primero
            .map(|ruta| {
                Button::new(t!("Verlo en el Finder"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        if tx.reveal_path(&ruta).ha_fallado("macOS") {
                            s.avisar(Tono::Mal(Sujeto::archivo(&ruta)), t!("No se encuentra"));
                        }
                    })
                    .build(&l.k)
                    .key("ver-lo-que-queda")
            })
            .into_iter()
            .collect(),
        Button::new(t!("Cerrar Undaload"))
            .skin(principal(&l.k, &l.tk))
            .on_press(despedida::cerrar)
            .build(&l.k)
            .key("cerrar-del-todo"),
    );
    (
        if fin.fallos.is_empty() {
            t!("Undaload está en la Papelera")
        } else {
            t!("Queda algo por quitar")
        },
        "",
        cuerpo,
        pie,
    )
}
