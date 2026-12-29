//! Lo que Undine recuerda de la persona: sus filas en Ajustes y el cuadro para corregir una.

use rune::{El, TextEdit, Tx, col, row};
use rune_kit::{Button, ButtonVariant, TextInput};
use undaload_engines::apuntes::{Apunte, MAX_APUNTE};

use super::Lienzo;
use super::ajustes::{Ajuste, Mando, fila, fila_con_mas, interruptor};
use super::dialogos::{Partes, botones, hueco, principal_boton};
use super::piezas::{dato, peligro};
use crate::apuntes;
use crate::idioma::text;
use crate::state::{Dialogo, State};

pub(super) fn en_ajustes(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    let recordar = fila_con_mas(
        s,
        l,
        t!("Que Undine te recuerde"),
        t!("Tus gustos, tu idioma y lo que ya has visto"),
        t!("Lo apunta ella al hablar contigo; se guarda en este Mac y no sale de tu casa. De lo que le digas en privado no apunta nada, y una contraseña no la apunta nunca. Con un modelo de Internet, ni apunta ni usa lo que sabe de ti. Si lo quitas, lo apuntado se queda hasta que lo borres."),
        interruptor(
            l,
            t!("Que Undine te recuerde"),
            s.preferencias.que_recuerde,
            apuntes::alternar,
        ),
    )
    .tambien(t!("memoria recuerdos engram asistente"));
    let abierta = s.recuerda.lista.is_some();
    let ver = Button::new(if abierta { t!("Ocultar") } else { t!("Ver") })
        .disabled(s.recuerda.mirando && !abierta)
        .on_press(if abierta {
            apuntes::plegar
        } else {
            apuntes::ver
        })
        .build(&l.k)
        .label(if abierta {
            t!("Ocultar lo que recuerda de ti")
        } else {
            t!("Ver lo que recuerda de ti")
        })
        .key("ver-lo-que-recuerda");
    let suyos = fila(
        l,
        t!("Lo que recuerda de ti"),
        t!("Míralo, corrígelo o bórralo"),
        Mando::pequeno(ver),
    )
    .debajo(s.recuerda.lista.as_deref().map(|lista| todos(s, l, lista)))
    .tambien(t!("memoria recuerdos engram asistente borrar"));
    let en_el_movil = fila(
        l,
        t!("También desde el móvil"),
        t!("Quien coja un móvil emparejado podrá preguntarle lo que sabe de ti"),
        interruptor(
            l,
            t!("También desde el móvil"),
            s.preferencias.recuerda_en_el_movil,
            apuntes::alternar_en_el_movil,
        ),
    )
    .tambien(t!("memoria recuerdos engram asistente"));
    vec![recordar, en_el_movil, suyos]
}

fn todos(s: &State, l: &Lienzo, lista: &[Apunte]) -> El {
    let caja = col()
        .key("lo-que-recuerda")
        .role("list")
        .label(t!("Lo que recuerda de ti"))
        .w_full()
        .pb(12.0);
    if apuntes::recuperando(s) {
        let dice = t!(
            "Se había estropeado lo que recuerda de ti. Lo está sacando otra vez de las conversaciones, y va saliendo aquí."
        );
        return caja
            .child(dato(l, dice).wrap_anywhere().py(6.0))
            .children(lista.iter().map(|a| uno(s, l, a)))
            .child(borrar_todo(s, l));
    }
    if lista.is_empty() {
        return caja.child(dato(l, t!("Todavía no ha apuntado nada")).py(6.0));
    }
    caja.children(lista.iter().map(|a| uno(s, l, a)))
        .child(borrar_todo(s, l))
}

fn uno(s: &State, l: &Lienzo, a: &Apunte) -> El {
    if s.recuerda.borrando == Some(a.id) {
        return borrar_uno(l, a);
    }
    let (id, suyo) = (a.id, a.clone());
    row()
        .key(format!("apunte-{id}"))
        .role("listitem")
        .w_full()
        .py(6.0)
        .gap(8.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(a.dice.clone())
                        .font(l.k.ty.body)
                        .color(l.tk.tinta[0])
                        .wrap_anywhere(),
                )
                .child(dato(l, tema_y_dia(a)).wrap_anywhere()),
        )
        .child(
            Button::new(t!("Cambiar"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| apuntes::pedir_cambio(s, &suyo))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Cambiar lo de {}", a.tema)))
                .key("cambiar"),
        )
        .child(
            Button::new(t!("Borrar"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| s.recuerda.borrando = Some(id))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Borrar lo de {}", a.tema)))
                .key("borrar"),
        )
}

/// De qué va y cuándo lo dijo.
fn tema_y_dia(a: &Apunte) -> String {
    let cuando = a.de.donde.last().map(|d| crate::formato::fecha(d.cuando));
    match cuando {
        Some(dia) => format!("{} · {dia}", a.tema),
        None => a.tema.clone(),
    }
}

/// Antes de borrarlo se dice todo lo que se va con él.
fn borrar_uno(l: &Lienzo, a: &Apunte) -> El {
    let id = a.id;
    let que = apuntes::que_se_borra(a);
    col()
        .key(format!("apunte-{id}"))
        .role("listitem")
        .w_full()
        .py(6.0)
        .gap(6.0)
        .child(
            text(a.dice.clone())
                .font(l.k.ty.body)
                .color(l.tk.tinta[0])
                .wrap_anywhere(),
        )
        .children(que.map(|que| dato(l, que).wrap_anywhere()))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .justify_end()
                .child(
                    text(t!("¿Borrarlo? No se puede recuperar"))
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    Button::new(t!("No"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| s.recuerda.borrando = None)
                        .build(&l.k)
                        .label(t!("No borrar"))
                        .key("no-borrar"),
                )
                .child(
                    Button::new(t!("Borrar"))
                        .skin(peligro(&l.k))
                        .on_press(move |s: &mut State| apuntes::borrar(s, id))
                        .build(&l.k)
                        .label(t!("Borrar para siempre"))
                        .key("si-borrar"),
                ),
        )
}

/// Se pregunta ahí mismo: no va a la Papelera.
fn borrar_todo(s: &State, l: &Lienzo) -> El {
    let fila = row()
        .key("borrar-lo-que-recuerda")
        .w_full()
        .pt(8.0)
        .gap(8.0)
        .items_center()
        .justify_end();
    if !s.recuerda.por_borrar {
        return fila.child(
            Button::new(t!("Borrar todo"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| s.recuerda.por_borrar = true)
                .build(&l.k)
                .label(t!("Borrar todo lo que recuerda de ti"))
                .key("borrar-todo"),
        );
    }
    fila.child(
        text(t!("¿Borrarlo todo? No se puede recuperar"))
            .font(l.k.ty.ui_medium)
            .color(l.tk.tinta[0])
            .wrap()
            .grow(1.0)
            .min_w(0.0),
    )
    .child(
        Button::new(t!("No"))
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| s.recuerda.por_borrar = false)
            .build(&l.k)
            .label(t!("No borrar"))
            .key("no-borrar"),
    )
    .child(
        Button::new(t!("Borrar todo"))
            .skin(peligro(&l.k))
            .on_press(apuntes::borrar_todos)
            .build(&l.k)
            .label(t!("Borrar para siempre"))
            .key("si-borrar"),
    )
}

pub(super) fn cuadro(l: &Lienzo, tema: &str, texto: &TextEdit) -> Partes {
    let letras = texto.text.chars().count();
    let cabe = letras <= MAX_APUNTE;
    let cuerpo = col()
        .w_full()
        .gap(10.0)
        .child(hueco(
            l,
            TextInput::new(texto)
                .plain()
                .label(crate::idioma::dicho(tema.to_owned()))
                .width(None)
                .on_submit(|s: &mut State, _: &mut Tx| apuntes::corregir(s))
                .on_edit(|s: &mut State| match &mut s.dialogo {
                    Some(Dialogo::Apunte { texto, .. }) => texto,
                    _ => &mut s.consulta,
                })
                .build(&l.k)
                .key("apunte"),
        ))
        .children(
            (!cabe).then(|| dato(l, tf!("{letras} de {MAX_APUNTE} letras")).color(l.tk.warn)),
        );
    (
        t!("Lo que recuerda de ti"),
        t!("Escríbelo como quieras que lo recuerde. Vacío, se borra."),
        cuerpo,
        botones(
            l,
            principal_boton(l, t!("Guardar"), cabe)
                .on_press(apuntes::corregir)
                .build(&l.k)
                .key("guardar-apunte"),
        ),
    )
}
