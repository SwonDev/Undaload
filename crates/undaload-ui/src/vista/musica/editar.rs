//! Cambiar las etiquetas: los campos a un lado y, al otro, cómo va a quedar.

use crate::idioma::text;
use rune::{El, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, TextArea, TextInput};

use super::super::Lienzo;
use super::super::dialogos;
use super::super::piezas::{grupo, principal};
use crate::formato;
use crate::icons;
use crate::musica::etiquetar::{self, Campo};
use crate::state::State;

/// El cuadro, si se está editando algo.
pub(in crate::vista) fn cuadro(s: &State, l: &Lienzo) -> Option<El> {
    let e = s.musica.edicion.as_ref()?;
    let l = &l.en_vidrio();

    let titulo = match e.canciones.as_slice() {
        [(ruta, dice)] => dice
            .titulo
            .clone()
            .unwrap_or_else(|| crate::obra::de_cancion(ruta)),
        varias => tf!("{} canciones", formato::cantidad(varias.len() as u64)),
    };
    let mut campos = col()
        .key("campos-de-etiquetas")
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .gap(14.0);
    let mut pareja: Option<El> = None;
    for (i, f) in e.filas.iter().enumerate() {
        let de_varias = f.decia.is_none();
        let campo = if f.campo == Campo::Letra {
            TextArea::new(&f.texto)
                .plain()
                .label(crate::idioma::dicho(f.campo.nombre()))
                .auto_grow(4, 7)
                .width(None)
                .on_edit(move |s: &mut State| match &mut s.musica.edicion {
                    Some(e) => &mut e.filas[i].texto,
                    None => &mut s.musica.sobra,
                })
                .build(&l.k)
                .key(f.campo.clave())
        } else {
            let mut campo = TextInput::new(&f.texto)
                .plain()
                .label(crate::idioma::dicho(f.campo.nombre()))
                .width(None)
                .disabled(e.escribiendo)
                .on_edit(move |s: &mut State| match &mut s.musica.edicion {
                    Some(e) => &mut e.filas[i].texto,
                    // Se cerró entre la tecla y aquí: lo escrito no va a ninguna parte.
                    None => &mut s.musica.sobra,
                });
            if de_varias {
                campo = campo.placeholder(super::super::piezas::ayuda(t!("Cada una lo suyo")));
            }
            campo
                .on_submit(|s: &mut State, _: &mut rune::Tx| etiquetar::aplicar(s))
                .build(&l.k)
                .key(f.campo.clave())
        };
        let campo = dialogos::campo_con_titulo(l, f.campo.nombre(), campo)
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0);
        // Los que son un número van de dos en dos.
        let corto = matches!(
            f.campo,
            Campo::Ano | Campo::Disco | Campo::Pista | Campo::Genero
        );
        match (corto, pareja.take()) {
            (true, None) => pareja = Some(campo),
            (true, Some(otra)) => {
                campos = campos.child(row().w_full().gap(10.0).child(otra).child(campo));
            }
            (false, otra) => {
                campos = campos.children(otra).child(row().w_full().child(campo));
            }
        }
    }
    campos = campos.children(pareja);
    let previa = previa(e, l);
    let cambia = !e.vista_previa().is_empty();
    let dentro = if l.compacto {
        col().w_full().gap(18.0).child(campos).child(previa)
    } else {
        row()
            .w_full()
            .gap(26.0)
            .items_start()
            .child(campos)
            .child(previa.w(290.0))
    };
    let pie = dialogos::pie(
        l,
        vec![
            Button::new(t!("Cancelar"))
                .variant(ButtonVariant::Ghost)
                .disabled(e.escribiendo)
                .on_press(etiquetar::cancelar)
                .build(&l.k)
                .key("cancelar-etiquetas"),
        ],
        Button::new(crate::idioma::dicho(if e.escribiendo {
            t!("Cambiando…")
        } else {
            t!("Cambiar")
        }))
        .skin(principal(&l.k, &l.tk))
        .disabled(!cambia || e.escribiendo)
        .on_press(etiquetar::aplicar)
        .build(&l.k)
        .key("aplicar-etiquetas"),
    );
    Some(super::en_medio(dialogos::suelto(
        l,
        "cuadro-etiquetas",
        Some(716.0),
        tf!("Etiquetas de {titulo}"),
        [dentro, pie],
        (etiquetar::cancelar, cambia),
    )))
}

fn tachado(que: String) -> El {
    let largo = que.len();
    text(que).strike(0, largo, None)
}

/// Antes y después de lo que cambia, y qué pasa con el archivo.
fn previa(e: &crate::musica::Edicion, l: &Lienzo) -> El {
    let cambios = e.vista_previa();
    let mut pieza = col()
        .key("vista-previa")
        .role("region")
        .label(t!("Cómo queda"))
        .live_region(rune::LiveRegion::Polite)
        .w_full()
        .gap(12.0)
        .child(grupo(l, t!("Cómo queda")));
    if cambios.is_empty() {
        pieza = pieza.child(
            text(t!("Aún no has cambiado nada."))
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .wrap(),
        );
    }
    let corto = |t: &str| -> String {
        let una = t.lines().next().unwrap_or_default();
        let mas = t.lines().count() > 1;
        if t.is_empty() {
            t!("Sin nada").to_owned()
        } else if mas {
            format!("{una}…")
        } else {
            una.to_owned()
        }
    };
    for (campo, antes, despues, cuantas) in cambios {
        let nombre = if e.canciones.len() > 1 {
            tf!("{} · en {cuantas}", campo.nombre())
        } else {
            campo.nombre().to_owned()
        };
        pieza = pieza.child(
            col()
                .key(format!("cambia-{}", campo.clave()))
                .w_full()
                .gap(2.0)
                .child(text(nombre).font(l.k.ty.text_small).color(l.tk.tinta[1]))
                .child(
                    tachado(corto(&antes))
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[1])
                        .truncate(),
                )
                .child(
                    text(corto(&despues))
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap_anywhere()
                        .max_lines(3),
                ),
        );
    }
    let que = match (e.compartidas, e.canciones.len()) {
        (0, _) => {
            t!("El sonido no se toca: se comprueba antes de cambiar el archivo, y se puede deshacer.")
                .to_owned()
        }
        (n, total) if n == total => {
            t!("Se comparte con otros, y cambiar el archivo lo rompería. El cambio se verá solo en Undaload.")
                .to_owned()
        }
        (n, _) => tf!(
            "{n} se comparten con otros: en esas el cambio se verá solo en Undaload. Las demás se escriben \
             en su archivo, y se puede deshacer."
        ),
    };
    pieza.child(
        row()
            .w_full()
            .gap(8.0)
            .items_start()
            .child(
                el().pt(1.0)
                    .child(icon(&icons::SALUD, 15.0).color(l.tk.tinta[1])),
            )
            .child(
                text(que)
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .wrap()
                    .shrink(),
            ),
    )
}
