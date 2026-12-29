//! La lista de conversaciones con el asistente: se buscan, se renombran y se borran.

use crate::idioma::text;
use rune::{Align, El, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, TextInput};

use super::piezas::{
    ANCHO_AJUSTES, cabecera_con_vuelta, cuerpo, dato, leyendo, peligro, principal, vacio,
};
use super::{Lienzo, Turno, por_turnos};
use crate::conversaciones::{self, Ficha};
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::state::State;
use crate::vista::piezas::Dice as _;

/// La lista, en lugar de la conversación.
pub fn lista(s: &State, l: &Lienzo) -> El {
    let volver = IconButton::new(&icons::VOLVER)
        .variant(IconButtonVariant::Ghost)
        .dice(t!("Volver a la conversación"))
        .on_press(cerrar)
        .build(&l.k)
        .key("volver-a-la-conversacion");
    let (barra, mut dentro) =
        cabecera_con_vuelta(l, t!("Conversaciones"), ANCHO_AJUSTES, Some(volver));
    if s.conversaciones.lista.len() > 1 {
        dentro = dentro.child(
            Button::new(t!("Borrar todas"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| {
                    s.conversaciones.renombrando = None;
                    s.conversaciones.borrando = Some(String::new());
                })
                .build(&l.k)
                .key("borrar-todas"),
        );
    }

    let halladas = s.conversaciones.halladas();
    let mut filas = col()
        .key("conversaciones")
        .role("list")
        .label(t!("Conversaciones"))
        .w_full()
        .max_w(ANCHO_AJUSTES);
    if s.conversaciones.borrando.as_deref() == Some("") {
        let pregunta = confirmar(l, t!("¿Borrar todas para siempre?"), "todas");
        filas = filas.child(por_turnos(pregunta, Turno::Aparta, s.oceano.quieto.get()));
    }
    let ninguna = s.conversaciones.lista.is_empty();
    if halladas.is_empty() && !ninguna {
        let que = t!("En ninguna se dice eso. Prueba con otra palabra.");
        filas = filas.child(
            text(que)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .align(Align::Center)
                .wrap()
                .py(40.0),
        );
    }
    let hoy = formato::dia_de_aqui(crate::musica::ahora_unix()).0;
    let mut de = "";
    for f in halladas {
        let cuando = Cuando::de(f.tocada, hoy);
        if cuando.tramo != de {
            filas = filas.child(
                text(cuando.tramo)
                    .key(format!("tramo-{}", cuando.tramo))
                    .role("heading")
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .px(12.0)
                    .pt(if de.is_empty() { 4.0 } else { 16.0 })
                    .pb(4.0),
            );
            de = cuando.tramo;
        }
        filas = filas.child(fila(s, l, f, &cuando));
    }
    let mut pantalla = col()
        .key("lista-de-conversaciones")
        .w_full()
        .h_full()
        // Esté donde esté el teclado: recién abierta no lo tiene nada de aquí.
        .on_escape(|s: &mut State, _: &mut Tx| cerrar(s))
        .child(barra.child(dentro));
    if s.conversaciones.lista.len() > 1 {
        pantalla = pantalla.child(
            row()
                .w_full()
                .px(super::piezas::margen(l))
                .pb(10.0)
                .justify_center()
                .child(
                    el().w_full()
                        .max_w(ANCHO_AJUSTES)
                        .child(crate::vista::campo::de_aqui(
                            s,
                            TextInput::new(&s.conversaciones.filtro)
                                .label(t!("Buscar en las conversaciones"))
                                .placeholder(super::piezas::ayuda(t!("Buscar en lo que se dijo")))
                                .width(None)
                                .on_edit(|s: &mut State| &mut s.conversaciones.filtro)
                                .build(&l.k),
                            "filtro-conversaciones",
                            &s.conversaciones.filtro,
                            None,
                        )),
                ),
        );
    }
    let otra_vez = || {
        Button::new(t!("Reintentar"))
            .on_press(|s: &mut State| {
                conversaciones::empezar(s);
                s.avisar(
                    crate::state::Tono::Bien,
                    t!("Leyendo otra vez tus conversaciones"),
                );
            })
            .build(&l.k)
            .label(t!("Volver a leer las conversaciones"))
            .key("releer-conversaciones")
    };
    let fallo = match (&s.conversaciones.fallo, &s.conversaciones.sin_leer) {
        (Some(motivo), _) => Some(tf!("No se han podido leer las guardadas: {motivo}")),
        (None, Some((1, motivo))) => Some(tf!("Hay una que no se puede leer: {motivo}")),
        (None, Some((n, motivo))) => Some(tf!("Hay {n} que no se pueden leer: {motivo}")),
        (None, None) => None,
    };
    if let (true, Some(dicho)) = (ninguna, &fallo) {
        return pantalla.child(vacio(
            s,
            l,
            dicho,
            t!("Siguen en este Mac: no se ha borrado ninguna."),
            Some(otra_vez()),
        ));
    }
    if let Some(dicho) = fallo {
        pantalla = pantalla.child(
            row()
                .w_full()
                .px(super::piezas::margen(l))
                .justify_center()
                .child(
                    super::piezas::percance(l, "conversaciones-sin-leer", dicho, [otra_vez()])
                        .max_w(ANCHO_AJUSTES),
                ),
        );
    }
    if ninguna && s.conversaciones.leyendo.get() {
        let dicho = t!("Leyendo tus conversaciones");
        return pantalla.child(leyendo(s, l, "conversaciones-leyendo", dicho));
    }
    if ninguna {
        return pantalla.child(vacio(
            s,
            l,
            t!("Todavía no hay ninguna"),
            t!("Lo que hables con Undine se guarda solo, en este Mac."),
            Some(
                Button::new(t!("Empezar una conversación"))
                    .control_size(ControlSize::Large)
                    .skin(principal(&l.k, &l.tk))
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        conversaciones::empezar_otra(s);
                        tx.focus_when_shown("borrador", false);
                    })
                    .build(&l.k)
                    .key("empezar-una"),
            ),
        ));
    }
    pantalla.child(
        cuerpo(l, "cuerpo-conversaciones")
            .items_center()
            .child(filas),
    )
}

/// Escape deshace lo último que se empezó antes de cerrar la lista.
fn cerrar(s: &mut State) {
    let c = &mut s.conversaciones;
    if c.renombrando.take().is_none() && c.borrando.take().is_none() {
        conversaciones::dejar_la_lista(s);
    }
}

/// Cuándo se habló, visto desde hoy.
struct Cuando {
    /// Con cuáles va: «Hoy», «Ayer»…
    tramo: &'static str,
    /// Lo que dice su fila: debajo de «Hoy» y de «Ayer» basta la hora.
    corto: String,
    /// Lo mismo para quien lo oye, que no ve debajo de qué está.
    entero: String,
}

impl Cuando {
    fn de(unix: i64, hoy: i64) -> Self {
        let (dia, hora) = formato::dia_de_aqui(unix);
        let tramo = match hoy - dia {
            ..=0 => t!("Hoy"),
            1 => t!("Ayer"),
            2..=7 => t!("Los últimos 7 días"),
            8..=30 => t!("Los últimos 30 días"),
            _ => t!("Más antiguas"),
        };
        if hoy - dia <= 1 {
            return Self {
                tramo,
                entero: format!("{tramo}, {hora}"),
                corto: hora,
            };
        }
        let fecha = formato::fecha(unix);
        Self {
            tramo,
            entero: fecha.clone(),
            corto: fecha,
        }
    }
}

fn fila(s: &State, l: &Lienzo, f: &Ficha, cuando: &Cuando) -> El {
    let c = &s.conversaciones;
    let caja = el()
        .key(format!("conversacion-{}", f.id))
        .role("listitem")
        .w_full()
        .min_h(l.fila(56.0))
        .radius(l.tk.r_ctl);
    // La fila, su nombre a medio escribir y la pregunta se relevan en el mismo sitio.
    let quieto = s.oceano.quieto.get();
    let con = |clave: &'static str| {
        row()
            .key(clave)
            .w_full()
            .min_h(l.fila(56.0))
            .px(12.0)
            .gap(8.0)
            .items_center()
    };
    if let Some((_, escrito)) = c.renombrando.as_ref().filter(|(id, _)| *id == f.id) {
        let escribir = con("con-su-nombre")
            .child(
                TextInput::new(escrito)
                    .label(t!("Nombre de la conversación"))
                    .width(None)
                    .on_edit(|s: &mut State| {
                        // Solo se escribe con el campo a la vista, y entonces está.
                        &mut s.conversaciones.renombrando.get_or_insert_default().1
                    })
                    .on_submit(|s: &mut State, _: &mut Tx| conversaciones::poner_nombre(s))
                    .build(&l.k)
                    .key("nombre-conversacion")
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                Button::new(t!("Guardar"))
                    .skin(principal(&l.k, &l.tk))
                    .on_press(conversaciones::poner_nombre)
                    .build(&l.k)
                    .label(t!("Guardar el nombre"))
                    .key("guardar-nombre"),
            );
        return caja.child(por_turnos(escribir, Turno::Releva, quieto));
    }
    if c.borrando.as_ref() == Some(&f.id) {
        let pregunta = tf!("¿Borrar «{}» para siempre?", f.titulo);
        let pregunta = con("con-su-pregunta").child(confirmar(l, &pregunta, &f.id));
        return caja.child(por_turnos(pregunta, Turno::Releva, quieto));
    }
    let (abrir, renombrar, borrar) = (f.id.clone(), f.id.clone(), f.id.clone());
    let preguntas = match f.preguntas {
        1 => t!("1 mensaje tuyo").to_owned(),
        n => tf!("{} mensajes tuyos", formato::cantidad(n as u64)),
    };
    let abierta = if c.es_la_abierta(&f.id) {
        t!(" · Abierta")
    } else {
        ""
    };
    let a_la_vista = format!("{} · {preguntas}{abierta}", cuando.corto);
    let cuando = &cuando.entero;
    let dicho = format!("{cuando} · {preguntas}{abierta}");
    let entera = con("entera")
        .child(
            col()
                .key("abrir")
                .role("button")
                .label(crate::idioma::dicho(tf!(
                    "Abrir la conversación {} {dicho}",
                    f.titulo
                )))
                .focusable(true)
                .grow(1.0)
                .min_w(0.0)
                .py(8.0)
                .gap(2.0)
                .press_scale(0.99)
                .on_press(move |s: &mut State| conversaciones::abrir(s, &abrir))
                .child(
                    text(f.titulo.clone())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .help_when_truncated(f.titulo.clone()),
                )
                .child(dato(l, a_la_vista)),
        )
        .child(
            // La palabra, en cada fila, pesaba más que los nombres.
            IconButton::new(&icons::RENOMBRAR)
                .variant(IconButtonVariant::GhostMuted)
                .dice_corto(t!("Renombrar"), tf!("Renombrar «{}», {cuando}", f.titulo))
                .on_press(move |s: &mut State| conversaciones::renombrar(s, &renombrar))
                .build(&l.k)
                .key("renombrar"),
        )
        .child(
            IconButton::new(&icons::PAPELERA)
                .variant(IconButtonVariant::GhostMuted)
                .dice_corto(t!("Borrar"), tf!("Borrar «{}», {cuando}", f.titulo))
                .on_press(move |s: &mut State| {
                    s.conversaciones.renombrando = None;
                    s.conversaciones.borrando = Some(borrar.clone());
                })
                .build(&l.k)
                .key("borrar"),
        );
    caja.hover_fill(l.tk.fill[1])
        .on_secondary_press(menus::al_pulsar(Sobre::Conversacion(f.id.clone())))
        .child(por_turnos(entera, Turno::Releva, quieto))
}

/// Se pregunta en la propia fila: no va a la Papelera, y no hay vuelta atrás.
fn confirmar(l: &Lienzo, pregunta: &str, cual: &str) -> El {
    row()
        .key(format!("confirmar-{cual}"))
        .role("group")
        .label(crate::idioma::dicho(pregunta.to_owned()))
        .w_full()
        .py(8.0)
        .gap(8.0)
        .items_center()
        .child(
            text(pregunta.to_owned())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap_anywhere()
                .max_lines(2)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            Button::new(t!("No"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| s.conversaciones.borrando = None)
                .build(&l.k)
                .label(t!("No borrar"))
                .key("no-borrar"),
        )
        .child(
            Button::new(t!("Borrar"))
                .skin(peligro(&l.k))
                .on_press(conversaciones::borrar)
                .build(&l.k)
                .label(t!("Borrar para siempre"))
                .key("si-borrar"),
        )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cada_una_va_con_las_de_su_dia_en_la_hora_de_este_mac() {
        // Un día fijo de diciembre: en los que cambia la hora, las doce no se sacan restando.
        let ahora = 1_798_000_000;
        let (hoy, hora) = formato::dia_de_aqui(ahora);
        let (h, m) = hora.split_once(':').expect("con minutos");
        let desde_las_doce =
            h.parse::<i64>().expect("h") * 3_600 + m.parse::<i64>().expect("m") * 60;
        let doce = ahora - desde_las_doce - ahora % 60;
        let de = |unix| Cuando::de(unix, hoy);
        assert_eq!(
            (de(doce).tramo, de(doce).corto.as_str()),
            (t!("Hoy"), "0:00")
        );
        let anoche = de(doce - 60);
        assert_eq!((anoche.tramo, anoche.corto.as_str()), (t!("Ayer"), "23:59"));
        assert_eq!(anoche.entero, "Ayer, 23:59");
        let dia = 86_400;
        // Lejos de las doce, que un cambio de hora no los mueva de día.
        for (hace, tramo) in [
            (3, "Los últimos 7 días"),
            (20, "Los últimos 30 días"),
            (400, "Más antiguas"),
        ] {
            let suyo = de(doce + dia / 2 - hace * dia);
            assert_eq!(suyo.tramo, tramo);
            assert_eq!(suyo.corto, suyo.entero);
        }
    }
}
