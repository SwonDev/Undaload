//! Los cuadros de por dónde se busca y por dónde se sale: añadir una web y poner el proxy.

use crate::idioma::text;
use rune::{El, TextEdit, Tx, col, row};
use rune_kit::{Button, ButtonVariant, SegmentedControl, TextInput};
use undaload_sources::category::Category;

use super::Lienzo;
use super::ajustes::interruptor;
use super::dialogos::{Partes, botones, campo_con_titulo, cancelar, pie};
use super::marea::olita;
use super::piezas::{ayuda, dato, estado, principal};
use crate::icons;
use crate::proxy;
use crate::state::{Dialogo, State};
use crate::webs::{self, Hallazgo, Prueba};

/// De qué puede ser lo que da una web. Lo de los demás tipos tiene sus propias fuentes.
const DE_QUE: [Category; 7] = [
    Category::Movies,
    Category::Tv,
    Category::Music,
    Category::Libros,
    Category::Games,
    Category::Programas,
    Category::Otros,
];

fn de_web(s: &mut State) -> Option<&mut webs::Cuadro> {
    match &mut s.dialogo {
        Some(Dialogo::Web(c)) => Some(c),
        _ => None,
    }
}

/// Un campo del cuadro con su nombre encima. `titulo` es lo que se ve y `nombre`, lo que se oye.
fn campo(
    l: &Lienzo,
    clave: &'static str,
    (titulo, nombre): (&'static str, &'static str),
    texto: &TextEdit,
    ejemplo: &'static str,
    cual: fn(&mut State) -> &mut TextEdit,
    seguir: fn(&mut State),
) -> El {
    let campo = TextInput::new(texto)
        .plain()
        .label(crate::idioma::dicho(nombre))
        .placeholder(ayuda(ejemplo))
        .width(None)
        .on_edit(cual)
        .on_submit(move |s: &mut State, _: &mut Tx| seguir(s));
    campo_con_titulo(l, titulo, campo.build(&l.k).key(clave))
}

/// Añadir una web: la dirección de una búsqueda, la palabra y, ya probada, lo que ha dado.
pub(super) fn cuadro(s: &State, l: &Lienzo) -> Partes {
    let Some(Dialogo::Web(c)) = &s.dialogo else {
        return ("", "", rune::el(), rune::el());
    };
    let hallada = c.hallada();
    let probando = matches!(c.prueba, Prueba::Probando);
    let direccion = campo(
        l,
        "web-direccion",
        (
            t!("Dirección de la página de resultados"),
            t!("Dirección de la página de resultados"),
        ),
        &c.direccion,
        "https://ejemplo.org/buscar?q=faros",
        |s| match &mut s.dialogo {
            Some(Dialogo::Web(c)) => &mut c.direccion,
            _ => &mut s.consulta,
        },
        webs::seguir,
    );
    let palabra = campo(
        l,
        "web-palabra",
        (t!("Lo que buscaste"), t!("Lo que buscaste")),
        &c.palabra,
        "faros",
        |s| match &mut s.dialogo {
            Some(Dialogo::Web(c)) => &mut c.palabra,
            _ => &mut s.consulta,
        },
        webs::seguir,
    );
    let mut cuerpo = col().w_full().gap(12.0).child(direccion).child(palabra);
    cuerpo = match (&c.prueba, hallada) {
        _ if probando => cuerpo.child(
            row()
                .gap(10.0)
                .items_center()
                .child(olita(l))
                .child(dato(l, t!("Buscando en ella dos veces, sin prisa"))),
        ),
        (_, Some(h)) => cuerpo.child(encontrado(l, h)).child(como_se_guarda(l, c)),
        (Prueba::Fallo(motivo), None) => cuerpo.child(estado(l, &icons::ALERTA, motivo.clone(), l.tk.bad)),
        _ => cuerpo.child(
            text(t!("Se prueba antes de guardarla. Vale con las que se pueden usar sin entrar y sin demostrar que eres una persona."))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[2])
                .wrap(),
        ),
    };
    let pie = botones(
        l,
        Button::new(crate::idioma::dicho(if hallada.is_some() {
            t!("Añadir web")
        } else {
            t!("Probar"; "si vale")
        }))
        .skin(principal(&l.k, &l.tk))
        .disabled(
            probando || c.direccion.text.trim().is_empty() || c.palabra.text.trim().is_empty(),
        )
        .on_press(|s: &mut State| webs::seguir(s))
        .build(&l.k)
        .key("seguir-web"),
    );
    (
        t!("Buscar también en una web"),
        t!("Busca algo en ella con tu navegador y pega aquí la dirección que te queda."),
        cuerpo,
        pie,
    )
}

/// Lo que ha dado la búsqueda de prueba.
fn encontrado(l: &Lienzo, h: &Hallazgo) -> El {
    let resumen = match h.cuantos {
        1 => t!("Ha dado 1 resultado").to_owned(),
        n => tf!("Ha dado {n} resultados"),
    };
    col()
        .key("web-hallada")
        .w_full()
        .gap(8.0)
        .child(estado(l, &icons::HECHO, resumen, l.tk.ok))
        .children(h.muestra.iter().enumerate().map(|(i, (titulo, que))| {
            row()
                .key(format!("muestra-{i}"))
                .w_full()
                .pl(26.0)
                .gap(12.0)
                .items_center()
                .child(
                    text(titulo.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .min_w(0.0)
                        .grow(1.0),
                )
                .child(dato(l, *que))
        }))
        .children(h.ojo.clone().map(|ojo| dato(l, ojo).wrap().max_lines(0)))
}

fn como_se_guarda(l: &Lienzo, c: &webs::Cuadro) -> El {
    let nombre = campo(
        l,
        "web-nombre",
        (t!("Nombre"), t!("Nombre")),
        &c.nombre,
        t!("Cómo la llamas"),
        |s| match &mut s.dialogo {
            Some(Dialogo::Web(c)) => &mut c.nombre,
            _ => &mut s.consulta,
        },
        webs::seguir,
    );
    let opcion = |cual: Option<Category>, nombre: &'static str| {
        let puesta = c.categoria == cual;
        Button::new(crate::idioma::dicho(nombre))
            .variant(if puesta {
                ButtonVariant::Neutral
            } else {
                ButtonVariant::Ghost
            })
            .control_size(rune_kit::ControlSize::Small)
            .on_press(move |s: &mut State| {
                if let Some(c) = de_web(s) {
                    c.categoria = cual;
                }
            })
            .build(&l.k)
            .role("radio")
            .checked(puesta)
            .key(format!("web-de-{nombre}"))
    };
    col().w_full().gap(12.0).child(nombre).child(
        col()
            .w_full()
            .gap(6.0)
            .child(dato(l, t!("Qué tiene")))
            .child(
                row()
                    .role("radiogroup")
                    .label(t!("Qué tiene"))
                    .w_full()
                    .gap(4.0)
                    .flex_wrap()
                    .child(opcion(None, t!("De todo")))
                    .children(DE_QUE.map(|q| opcion(Some(q), q.label()))),
            ),
    )
}

fn de_proxy(s: &mut State) -> Option<&mut proxy::Cuadro> {
    match &mut s.dialogo {
        Some(Dialogo::Proxy(c)) => Some(c),
        _ => None,
    }
}

/// Poner el proxy.
pub(super) fn cuadro_proxy(s: &State, l: &Lienzo) -> Partes {
    let Some(Dialogo::Proxy(c)) = &s.dialogo else {
        return ("", "", rune::el(), rune::el());
    };
    let clase = SegmentedControl::new(&["HTTP", "SOCKS5"], Some(usize::from(c.socks)))
        .label(t!("Clase de proxy"))
        .width(None)
        .on_pick(|s: &mut State, i: usize, _: &mut Tx| {
            if let Some(c) = de_proxy(s) {
                c.socks = i == 1;
            }
        })
        .build(&l.k)
        .key("proxy-clase");
    macro_rules! hueco_de {
        ($campo:ident, $clave:literal, $titulo:expr, $nombre:expr, $ayuda:expr) => {
            campo(
                l,
                $clave,
                ($titulo, $nombre),
                &c.$campo,
                $ayuda,
                |s| match &mut s.dialogo {
                    Some(Dialogo::Proxy(c)) => &mut c.$campo,
                    _ => &mut s.consulta,
                },
                proxy::comprobar_y_usar,
            )
        };
    }
    let servidor = hueco_de!(
        servidor,
        "proxy-servidor",
        t!("Servidor"),
        t!("Servidor del proxy"),
        "proxy.ejemplo.com"
    );
    let puerto = hueco_de!(
        puerto,
        "proxy-puerto",
        t!("Puerto"),
        t!("Puerto del proxy"),
        "1080"
    );
    let usuario = hueco_de!(
        usuario,
        "proxy-usuario",
        t!("Usuario"),
        t!("Usuario del proxy"),
        t!("Si lo pide")
    );
    let puesta = !s.preferencias.proxy.usuario.is_empty();
    let clave = hueco_de!(
        clave,
        "proxy-clave",
        t!("Contraseña"),
        t!("Contraseña del proxy"),
        if puesta {
            t!("La que ya está guardada")
        } else {
            t!("Si la pide")
        }
    );
    let par = |ancho: f32, a: El, b: El| {
        if l.compacto {
            col().w_full().gap(12.0).child(a).child(b)
        } else {
            row()
                .w_full()
                .gap(10.0)
                .items_start()
                .child(a.grow(1.0).min_w(0.0))
                .child(b.w(ancho))
        }
    };
    let mitad = (super::dialogos::interior(l) - 10.0) / 2.0;
    let torrents = interruptor(l, t!("También los torrents"), c.torrents, |s| {
        if let Some(c) = de_proxy(s) {
            c.torrents = !c.torrents;
        }
    });
    let aviso = if c.probando {
        row()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Probando si llega a Internet por él")))
    } else if let Some(motivo) = &c.fallo {
        estado(l, &icons::ALERTA, motivo.clone(), l.tk.bad)
    } else if c.torrents {
        dato(
            l,
            t!("Los torrents irán más despacio: solo hablarán con quien puedan llamar ellos y con los rastreadores de webs, y nadie podrá llamar a este Mac."),
        )
        .max_lines(0)
    } else {
        dato(
            l,
            t!("Van por él las búsquedas, las fichas, las descargas directas y el navegador. Los torrents, por tu conexión."),
        )
        .max_lines(0)
    };
    let cuerpo = col()
        .w_full()
        .gap(12.0)
        .child(clase)
        .child(par(110.0, servidor, puerto))
        .child(par(mitad, usuario, clave))
        .child(
            row()
                .w_full()
                .py(2.0)
                .gap(16.0)
                .items_center()
                .child(
                    text(t!("También los torrents"))
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .min_w(0.0)
                        .grow(1.0),
                )
                .child(torrents.el),
        )
        .child(aviso.min_h(l.k.text_size(38.0)));
    let quitar = s.preferencias.proxy.hay().then(|| {
        Button::new(t!("Quitar"))
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| proxy::quitar(s))
            .build(&l.k)
            .label(t!("Quitar el proxy y olvidar su contraseña"))
            .key("quitar-proxy")
    });
    let usar = Button::new(t!("Probar y usar"))
        .skin(principal(&l.k, &l.tk))
        .disabled(c.probando || c.servidor.text.trim().is_empty())
        .on_press(|s: &mut State| proxy::comprobar_y_usar(s))
        .build(&l.k)
        .key("usar-proxy");
    let otros = [Some(cancelar(l)), quitar].into_iter().flatten().collect();
    (
        t!("Salir por un proxy"),
        t!("Si falla, no sale nada por fuera: se espera a que vuelva."),
        cuerpo,
        pie(l, otros, usar),
    )
}
