//! «Añadir tu Jellyfin o tu Emby»: los que hay en la red, o la dirección de uno, y con quién se entra.

use crate::idioma::text;
use rune::{El, TextEdit, Tx, col, el, icon, row};
use rune_kit::{Button, TextInput};
use undaload_engines::servidores::{Certificado, Hallado, Pega};

use crate::biblioteca::acciones::Cuadro;
use crate::icons;
use crate::servidores::{self, Entrada};
use crate::state::{Dialogo, State};
use crate::vista::Lienzo;
use crate::vista::dialogos::{Partes, botones, etiqueta, hueco};
use crate::vista::piezas::{ayuda, dato, peligro, principal};

type Cual = fn(&mut Entrada) -> &mut TextEdit;

fn campo(
    l: &Lienzo,
    clave: &'static str,
    [nombre, dentro]: [&'static str; 2],
    texto: &TextEdit,
    cual: Cual,
) -> El {
    let mut suyo = TextInput::new(texto)
        .plain()
        .label(crate::idioma::dicho(nombre))
        .placeholder(ayuda(dentro))
        .width(None)
        .on_edit(move |s: &mut State| match &mut s.dialogo {
            Some(Dialogo::Biblioteca(Cuadro::Servidor(e))) => cual(e),
            _ => &mut s.biblioteca.buscar,
        })
        .on_submit(|s: &mut State, _: &mut Tx| servidores::entrar(s));
    if texto.is_secure() {
        suyo = suyo.secure();
    }
    col()
        .w_full()
        .gap(8.0)
        .child(etiqueta(l, nombre))
        .child(hueco(l, suyo.build(&l.k).key(clave)))
}

pub(super) fn partes(l: &Lienzo, e: &Entrada) -> Partes {
    let ancho = |campo: El| el().grow(1.0).min_w(l.k.text_size(180.0)).child(campo);
    let cuerpo = col()
        .w_full()
        .gap(12.0)
        .children((!e.vuelve).then(|| en_la_red(l, e)))
        .child(campo(
            l,
            "servidor-direccion",
            [t!("Dirección"), t!("192.168.1.20 o nas.local")],
            &e.direccion,
            |e| &mut e.direccion,
        ))
        .child(
            row()
                .w_full()
                .gap(10.0)
                .flex_wrap()
                .child(ancho(campo(
                    l,
                    "servidor-usuario",
                    [t!("Usuario"), t!("Con el que entras allí")],
                    &e.usuario,
                    |e| &mut e.usuario,
                )))
                .child(ancho(campo(
                    l,
                    "servidor-contrasena",
                    [t!("Contraseña"), t!("Si la tiene")],
                    &e.contrasena,
                    |e| &mut e.contrasena,
                ))),
        )
        .children(e.por_confiar().map(|c| por_confiar(l, c)))
        .child(match &e.fallo {
            Some(fallo) => text(fallo.clone())
                .key("servidor-fallo")
                .role("alert")
                .font(l.k.ty.text_small)
                .color(l.tk.bad)
                .wrap(),
            None => dato(
                l,
                t!("La contraseña se usa una vez y no se guarda. Nada de esto sale de tu red."),
            )
            .max_lines(0),
        });
    let entrar = if let Some(c) = e.por_confiar() {
        es_el_mio(l, c, servidores::confiar_y_entrar)
    } else {
        Button::new(crate::idioma::dicho(if e.entrando {
            t!("Entrando…")
        } else {
            t!("Entrar")
        }))
        .skin(principal(&l.k, &l.tk))
        .disabled(!e.se_puede())
        .on_press(servidores::entrar)
        .build(&l.k)
        .key("aceptar-biblioteca")
    };
    (
        if e.vuelve {
            t!("Volver a entrar en tu servidor")
        } else {
            t!("Añadir tu Jellyfin o tu Emby")
        },
        t!(
            "Lo que tienes en él sale en la Biblioteca, junto a lo de este Mac, y se ve sin copiarlo."
        ),
        cuerpo,
        botones(l, entrar),
    )
}

/// Si es otro que el de antes no se le pone fácil: es lo que se vería si alguien se hiciera pasar por él.
fn es_el_mio(l: &Lienzo, c: &Certificado, hacer: fn(&mut State)) -> El {
    let boton = Button::new(t!("Es el mío, confiar en él"));
    if c.pega == Pega::HaCambiado {
        boton.skin(peligro(&l.k))
    } else {
        boton.skin(principal(&l.k, &l.tk))
    }
    .on_press(hacer)
    .build(&l.k)
    .key("confiar-certificado")
}

/// De quién es, por qué no vale y su huella entera, para compararla.
fn por_confiar(l: &Lienzo, c: &Certificado) -> El {
    let tinta = if c.pega == Pega::HaCambiado {
        l.tk.bad
    } else {
        l.tk.tinta[1]
    };
    col()
        .key("certificado")
        .role("alert")
        .w_full()
        .gap(8.0)
        .child(
            text(servidores::por_que_no_vale(c))
                .font(l.k.ty.text_small)
                .color(tinta)
                .wrap(),
        )
        .child(
            dato(
                l,
                t!("Compara su huella SHA-256 con la que enseña el servidor en su página. Si es la misma, es el tuyo."),
            )
            .max_lines(0),
        )
        .child(
            text(c.a_la_vista())
                .key("huella-del-certificado")
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .font_features([(*b"tnum", 1)])
                .selectable(true)
                .wrap(),
        )
}

/// El certificado de uno en el que ya se había entrado, y si es el suyo.
pub(super) fn certificado(l: &Lienzo, c: &Certificado) -> Partes {
    let titulo = if c.pega == Pega::HaCambiado {
        t!("Este servidor enseña otro certificado")
    } else {
        t!("El certificado de tu servidor no vale")
    };
    (
        titulo,
        t!(
            "Hasta que digas que es el tuyo no se habla con él: ni le llega tu sesión ni lo que ves."
        ),
        por_confiar(l, c),
        botones(l, es_el_mio(l, c, servidores::confiar)),
    )
}

/// Los que han contestado. Mientras se busca se dice, y si no hay ninguno, qué hacer.
fn en_la_red(l: &Lienzo, e: &Entrada) -> El {
    let caja = col()
        .key("servidores-hallados")
        .w_full()
        .gap(6.0)
        .live_region(rune::LiveRegion::Polite);
    match &e.hallados {
        None => caja.child(dato(l, t!("Buscando en tu red…"))),
        // El de esa dirección ya ha contestado: lo que hay que decir es lo suyo.
        Some(h) if h.is_empty() && (e.fallo.is_some() || e.por_confiar().is_some()) => caja,
        Some(h) if h.is_empty() => {
            let que = if e.direccion.text.trim().is_empty() {
                t!("No ha contestado ninguno. Si está encendido, escribe su dirección.")
            } else {
                t!("No ha contestado ninguno. Prueba a entrar con la dirección que has escrito.")
            };
            caja.child(dato(l, que).max_lines(0))
        }
        Some(h) => caja.children(
            h.iter()
                .map(|h| hallado(l, h, e.direccion.text == h.direccion)),
        ),
    }
}

fn hallado(l: &Lienzo, h: &Hallado, puesto: bool) -> El {
    let suyo = h.clone();
    let mut fila = row()
        .key(format!("servidor-hallado-{}", h.id))
        .role("radio")
        .checked(puesto)
        .label(crate::idioma::dicho(tf!(
            "{}, {} en {}",
            h.nombre,
            h.tipo.nombre(),
            h.direccion
        )))
        .w_full()
        .padding(10.0)
        .gap(12.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .press_scale(0.99)
        .on_press(move |s: &mut State| servidores::elegir(s, &suyo));
    fila = if puesto {
        fila.fill(l.tk.sel_bg()).border(1.0, l.tk.accent)
    } else {
        fila.border(1.0, l.tk.line[1]).hover_fill(l.tk.fill[1])
    };
    fila.child(icon(&icons::SERVIDOR, 18.0).color(if puesto { l.tk.accent } else { l.tk.tinta[1] }))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(h.nombre.clone())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(dato(l, format!("{} · {}", h.tipo.nombre(), h.direccion)).truncate()),
        )
}
