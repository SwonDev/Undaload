//! Lo que se abre al lado de la página, y la página de inicio.

use crate::idioma::text;
use rune::{El, ScrollSpec, Tx, col, el, icon, row};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Switch, TextInput,
};
use undaload_navega::dicho::Por;
use undaload_navega::direccion::{self, Buscador};
use undaload_navega::pagina::Clase;

use super::estado::{Cifrado, Filtro, Nav, Panel, Pestana, Ventana};
use super::libro::{self, Hacia, Marcador};
use super::portadas;
use super::vista::{PANEL, del_filtro, en};
use crate::formato;
use crate::icons;
use crate::vista::Lienzo;
use crate::vista::piezas::Dice as _;
use crate::vista::piezas::{DIANA, dato, estado, pestana as ficha, principal};
use crate::vista::portadas::{quieta, semilla};
use crate::vista::trama::{Agua, tramado_quieto};

/// Filas que se montan de una lista. El historial entero se busca, no se recorre.
const FILAS: usize = 200;

/// Un panel con su cabecera.
pub fn panel(n: &Nav, v: &Ventana, l: &Lienzo, cual: Panel) -> El {
    let (titulo, dentro) = match cual {
        Panel::Bajar => (t!("Para descargar"), bajar(n, v, l)),
        Panel::Sitio => (t!("Esta web"), sitio(n, v, l)),
        Panel::Historial => (t!("Historial"), historial(n, v, l)),
        Panel::Marcadores => (t!("Marcadores"), marcadores(n, v, l)),
        Panel::Pestanas => (t!("Pestañas"), pestanas(v, l)),
        Panel::Ajustes => (t!("Ajustes del navegador"), ajustes(n, v, l)),
    };
    let caja = col()
        .key("panel")
        .role("region")
        .label(crate::idioma::dicho(titulo))
        .h_full()
        .fill(l.tk.panel())
        .clip_rounded(if l.compacto { 0.0 } else { l.tk.r_card })
        .child(
            row()
                .w_full()
                .h(l.k.text_size(48.0))
                .pl(16.0)
                .pr(8.0)
                .items_center()
                .child(
                    text(titulo)
                        .role("heading")
                        .font(l.k.ty.body_medium)
                        .color(l.tk.tinta[0])
                        .grow(1.0),
                )
                .child(
                    IconButton::new(&icons::QUITAR)
                        .variant(IconButtonVariant::GhostMuted)
                        .dice(tf!("Cerrar {}", titulo.to_lowercase()))
                        .on_press(en(&v.clave, |n, c| {
                            if let Some(v) = n.de_mut(c) {
                                v.panel = None;
                            }
                        }))
                        .build(&l.k)
                        .key("cerrar-panel"),
                ),
        )
        .child(dentro);
    if l.compacto {
        caja.w_full()
    } else {
        caja.w(PANEL).radius(l.tk.r_card).border(1.0, l.tk.line[0])
    }
}

fn lista(clave: &'static str) -> El {
    col()
        .key(clave)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(8.0)
        .pb(16.0)
        .scroll(ScrollSpec::default())
}

/// Lo que se dice cuando no hay nada.
fn nada(l: &Lienzo, dice: &str) -> El {
    text(dice)
        .font(l.k.ty.ui)
        .color(l.tk.tinta[1])
        .wrap()
        .px(16.0)
        .py(4.0)
}

// ------------------------------------------------------------------------------------------------ bajar

fn bajar(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    let Some(p) = v.actual().filter(|p| p.cuantas() > 0) else {
        return nada(
            l,
            t!("Aquí no hay nada que descargar. Si aparece algo al pulsar, saldrá aquí solo."),
        );
    };
    let cuantas = p.cuantas();
    let mut filas = lista("para-bajar").gap(2.0);
    if p.cosas.video {
        filas = filas.child(de_bajar(
            v,
            l,
            "video-de-la-pagina".to_owned(),
            &icons::VIDEO,
            &p.titulo(),
            t!("El vídeo de esta página, con sus calidades"),
            p.url().to_owned(),
        ));
    }
    for (i, c) in p.cosas.cosas.iter().enumerate() {
        let icono = match c.clase {
            Clase::Iman => &icons::IMAN,
            Clase::Ed2k => &icons::MUNDO,
            Clase::Torrent => &icons::RED,
            Clase::Video => &icons::VIDEO,
            Clase::Audio => &icons::MUSICA,
            Clase::Archivo => &icons::DOCUMENTO,
        };
        let que = match c.clase {
            Clase::Archivo => crate::obra::clase_de_archivo(&c.nombre),
            _ => None,
        };
        let nombre = if c.nombre.is_empty() {
            c.clase.nombre()
        } else {
            &c.nombre
        };
        filas = filas.child(de_bajar(
            v,
            l,
            format!("cosa-{i}"),
            icono,
            nombre,
            que.unwrap_or(c.clase.nombre()),
            c.url.clone(),
        ));
    }
    // Quien va por Tor cuenta con que todo va por ahí, y lo que se comparte entre todos no puede.
    let de_todos = |c: &undaload_navega::pagina::Cosa| {
        matches!(c.clase, Clase::Iman | Clase::Ed2k | Clase::Torrent)
    };
    let aviso = (n.por == Por::Tor && p.cosas.cosas.iter().any(de_todos)).then(|| {
        estado(
            l,
            &icons::ALERTA,
            t!("Los archivos y los vídeos van por Tor. Los torrents y eD2k no pueden: salen con tu conexión, y antes de empezar se pregunta"),
            l.tk.warn,
        )
        .px(16.0)
        .pb(10.0)
    });
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .children(aviso)
        .child(filas)
        .children((cuantas > 1).then(|| {
            row().w_full().padding(12.0).child(
                Button::new(crate::idioma::dicho(tf!("Descargar las {cuantas}")))
                    .skin(principal(&l.k, &l.tk))
                    .control_size(ControlSize::Large)
                    .on_press(en(&v.clave, |n, c| n.bajar_todo(c)))
                    .build(&l.k)
                    .key("bajar-todo")
                    .w_full(),
            )
        }))
}

fn de_bajar(
    v: &Ventana,
    l: &Lienzo,
    clave: String,
    icono: &'static rune::Icon,
    nombre: &str,
    que: &str,
    url: String,
) -> El {
    row()
        .key(clave.clone())
        .w_full()
        .min_h(l.fila(48.0))
        .pl(8.0)
        .pr(4.0)
        .py(4.0)
        .gap(10.0)
        .items_center()
        .child(icon(icono, 18.0).color(l.tk.tinta[1]))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(nombre.to_owned())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .help_when_truncated(nombre.to_owned()),
                )
                .child(dato(l, que.to_owned())),
        )
        .child(
            Button::new(t!("Descargar"))
                .control_size(ControlSize::Small)
                .on_press(en(&v.clave, move |n, c| n.bajar(c, vec![url.clone()])))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Descargar «{nombre}»")))
                .key(format!("bajar-{clave}")),
        )
}

// ---------------------------------------------------------------------------------------------- esta web

fn interruptor(
    l: &Lienzo,
    nombre: &'static str,
    nota: &str,
    puesto: bool,
    cambiar: impl Fn(&mut Nav) + 'static,
) -> El {
    row()
        .w_full()
        .py(10.0)
        .gap(12.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(nombre).font(l.k.ty.ui).color(l.tk.tinta[0]).wrap())
                .child(dato(l, nota.to_owned()).max_lines(0)),
        )
        .child(
            Switch::new(puesto)
                .flat()
                .track_on_color(l.tk.accent_fill)
                .on_toggle(cambiar)
                .build(&l.k)
                .min_h(DIANA)
                .label(crate::idioma::dicho(nombre))
                .key(format!("interruptor-{nombre}")),
        )
}

/// Por dónde va lo que se navega, dicho entero.
fn por_donde(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    let suya = v.actual().is_some_and(Pestana::por_mi_conexion);
    let cortada = v.actual().is_some_and(Pestana::por_tor);
    let (icono, dice) = match &n.por {
        Por::Tor if suya => (
            &icons::ALERTA,
            t!("Esta página va por tu conexión, como has pedido: la web ve tu dirección. Lo demás sigue por Tor").to_owned(),
        ),
        Por::Tor if n.relevado() => (
            &icons::ALERTA,
            t!("Tor no responde: vas por tu conexión normal, y las webs ven tu dirección. En cuanto vuelva, lo que abras irá \
             otra vez por él")
                .to_owned(),
        ),
        Por::Tor => (
            &icons::RED,
            t!("Vas por Tor, como tus búsquedas: la web no ve tu dirección, y la hora se la das en UTC. Al cerrar no queda nada en \
             este Mac")
                .to_owned(),
        ),
        Por::Vpn(_) => (
            &icons::RED,
            t!("Vas por tu VPN. Si se corta, la página no carga por otro lado").to_owned(),
        ),
        Por::Proxy => (
            &icons::RED,
            t!("Vas por tu proxy. Si falla, la página no carga por otro lado").to_owned(),
        ),
        Por::Normal if cortada => (
            &icons::RED,
            t!("La corta tu operador: esta web va por Tor, sin tus sesiones ni tus claves. Lo demás, por tu conexión")
                .to_owned(),
        ),
        Por::Normal => (
            &icons::RED,
            t!("Vas por tu conexión de siempre. Con una VPN o la búsqueda privada puestas en Undaload, irías por \
             ellas")
                .to_owned(),
        ),
    };
    estado(l, icono, dice, l.tk.tinta[1])
}

/// Por Tor: que esta web vea llegar a la persona desde otro sitio, o que vaya por su conexión, o que vuelva.
fn cambiar_de_camino(n: &Nav, v: &Ventana, l: &Lienzo, p: &Pestana) -> Option<El> {
    let boton = |que: &'static str, clave: &'static str, hacer: fn(&mut Nav, Option<&str>)| {
        Button::new(que)
            .variant(ButtonVariant::Neutral)
            .on_press(en(&v.clave, hacer))
            .build(&l.k)
            .key(clave)
    };
    let fila = row().w_full().gap(8.0).flex_wrap();
    if n.por == Por::Tor && p.por_mi_conexion() {
        return Some(fila.child(boton(
            t!("Volver a abrirla por Tor"),
            "otra-vez-por-tor",
            Nav::otra_vez_por_tor,
        )));
    }
    n.puede_cambiar_de_salida(p).then(|| {
        fila.child(boton(
            t!("Otra salida para esta página"),
            "otra-salida-de-esta",
            Nav::pedir_otra_salida,
        ))
        .child(boton(
            t!("Abrir por mi conexión"),
            "esta-por-mi-conexion",
            Nav::pedir_mi_conexion,
        ))
    })
}

fn sitio(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    let cuerpo = lista("esta-web").px(16.0).gap(10.0);
    let Some((p, sitio)) = v
        .actual()
        .filter(|p| !p.en_blanco())
        .and_then(|p| Some((p, direccion::sitio(p.url())?)))
    else {
        return cuerpo.child(por_donde(n, v, l)).child(del_filtro(n, l));
    };
    let sin_cifrar = p.url().starts_with("http://") && !p.url().contains(".onion");
    let ojo = |dice| Some(estado(l, &icons::ALERTA, dice, l.tk.warn));
    let cifrado = match p.cifrado() {
        Cifrado::No => ojo(t!(
            "Sin cifrar: quien esté en tu red puede ver lo que haces aquí"
        )),
        Cifrado::SinComprobar => ojo(t!("Sin comprobar: su certificado no vale")),
        Cifrado::NoSeSabe => None,
        Cifrado::Si if p.estado.progreso.is_none() && !p.estado.cifrada => ojo(t!(
            "La página llega cifrada, pero algo de lo que lleva dentro no"
        )),
        Cifrado::Si => Some(estado(
            l,
            &icons::PRIVADA,
            t!("La conexión con esta web va cifrada"),
            l.tk.tinta[1],
        )),
    };
    let quitado = n.libro.sin_filtro.contains(&sitio);
    let cuanto = (n.libro.tamano(p.url()) * 100.0).round();
    let mas = |icono, nombre: &'static str, hacia| {
        IconButton::new(icono)
            .variant(IconButtonVariant::Ghost)
            .dice(nombre)
            .on_press(en(&v.clave, move |n, c| n.ampliar(c, hacia)))
            .build(&l.k)
            .key(nombre)
    };
    cuerpo
        .child(
            text(sitio.clone())
                .role("heading")
                .font(l.k.ty.body_medium)
                .color(l.tk.tinta[0])
                .wrap_anywhere(),
        )
        .children(cifrado)
        .child(por_donde(n, v, l))
        .children(cambiar_de_camino(n, v, l, p))
        .child(interruptor(
            l,
            t!("Quitar anuncios y rastreo"),
            if quitado {
                t!("Aquí no se quita nada, tampoco las cookies de otras webs")
            } else {
                t!("Si la web falla sin ellos, quítalo solo aquí")
            },
            !quitado,
            en(&v.clave, |n, c| n.alternar_filtro(c)),
        ))
        // Puesto, ya lo dice el interruptor.
        .children((!quitado && n.filtro != Filtro::Puesto).then(|| del_filtro(n, l)))
        .child(
            row()
                .w_full()
                .py(6.0)
                .gap(4.0)
                .items_center()
                .child(
                    text(t!("Tamaño de la página"))
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .grow(1.0),
                )
                .child(mas(&icons::MENOS, t!("Reducir (⌘−)"), Hacia::Menos))
                .child(
                    text(tf!("{cuanto:.0} %"))
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[1])
                        .font_features([(*b"tnum", 1)]),
                )
                .child(mas(&icons::MAS, t!("Ampliar (⌘+)"), Hacia::Mas)),
        )
        .children(sin_cifrar.then(|| {
            Button::new(t!("No volver a entrar sin cifrar"))
                .on_press(en(&v.clave, |n, c| n.otra_vez_cifrada(c)))
                .build(&l.k)
                .key("otra-vez-cifrada")
        }))
}

// ------------------------------------------------------------------------------------------- lo recordado

fn campo_de_filtro(v: &Ventana, l: &Lienzo, que: &'static str) -> El {
    let clave = v.clave.clone();
    row().w_full().px(12.0).pb(8.0).child(
        TextInput::new(&v.filtro)
            .label(crate::idioma::dicho(que))
            .placeholder(crate::vista::piezas::ayuda(que))
            .width(None)
            .on_edit(
                move |n: &mut Nav| match n.ventanas.iter().position(|v| v.clave == clave) {
                    Some(i) => &mut n.ventanas[i].filtro,
                    None => &mut n.suelta,
                },
            )
            .build(&l.k)
            .key("filtro")
            .w_full(),
    )
}

/// Lo que quita una dirección de su lista.
type Quitar = fn(&mut Nav, &str);

/// De qué sitio es, de un vistazo: su inicial, siempre con la misma tinta. Su icono de verdad habría que pedírselo a la
/// web, y abrir una lista no le dice a nadie que se ha abierto.
fn letra(l: &Lienzo, url: &str) -> El {
    let sitio = direccion::sitio(url).unwrap_or_default();
    let inicial = sitio.chars().find(|c| c.is_alphanumeric());
    let tinta = l.tk.marea[(semilla(&sitio) % 4) as usize];
    let lado = l.k.text_size(28.0);
    row()
        .size(lado, lado)
        .items_center()
        .justify_center()
        .radius(l.tk.r_chip)
        .fill(tinta.alpha(0.22))
        .a11y_hidden()
        .child(match inicial {
            Some(c) => text(c.to_uppercase().to_string())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0]),
            None => icon(&icons::MUNDO, 16.0).color(l.tk.tinta[1]),
        })
}

/// Una página de una lista: un toque la abre y su cruz la quita.
fn de_pagina(
    v: &Ventana,
    l: &Lienzo,
    clave: String,
    titulo: &str,
    url: &str,
    quitar: Option<(&'static str, Quitar)>,
) -> El {
    let (abre, suya) = (url.to_owned(), url.to_owned());
    let titulo = if titulo.is_empty() {
        libro::visible(url)
    } else {
        titulo.to_owned()
    };
    row()
        .key(clave.clone())
        .w_full()
        .min_h(l.fila(46.0))
        .pr(4.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[1])
        .child(
            row()
                .key(format!("abrir-{clave}"))
                .role("link")
                .label(crate::idioma::dicho(format!(
                    "{titulo} {}",
                    libro::visible(url)
                )))
                .grow(1.0)
                .min_w(0.0)
                .px(8.0)
                .py(4.0)
                .gap(10.0)
                .items_center()
                .on_press(en(&v.clave, move |n, c| {
                    n.ir(c, &abre);
                    if let Some(v) = n.de_mut(c).filter(|v| v.panel.is_some()) {
                        v.panel = None;
                    }
                }))
                .child(letra(l, url))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text(titulo.clone())
                                .font(l.k.ty.ui)
                                .color(l.tk.tinta[0])
                                .truncate(),
                        )
                        .child(dato(l, libro::visible(url)).truncate()),
                ),
        )
        .children(quitar.map(|(que, hacer)| {
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .dice(tf!("{que} «{titulo}»"))
                .on_press(move |n: &mut Nav| hacer(n, &suya))
                .build(&l.k)
                .key(format!("quitar-{clave}"))
        }))
}

fn casa(v: &Ventana, titulo: &str, url: &str) -> bool {
    let todo = format!("{titulo} {}", libro::visible(url)).to_lowercase();
    v.filtro
        .text
        .to_lowercase()
        .split_whitespace()
        .all(|p| todo.contains(p))
}

fn historial(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    if n.por == Por::Tor {
        return nada(l, t!("Con la búsqueda privada no se apunta por dónde vas."));
    }
    if n.libro.visitas.is_empty() {
        return nada(
            l,
            if n.libro.recordar {
                t!("Aquí saldrán las páginas que vayas viendo. Se quedan solo en este Mac.")
            } else {
                t!("No se está apuntando nada. Se cambia en los ajustes del navegador.")
            },
        );
    }
    let mut filas = lista("historial");
    let (mut dia, mut hay) = (String::new(), false);
    for (i, x) in n
        .libro
        .visitas
        .iter()
        .filter(|x| casa(v, &x.titulo, &x.url) && n.se_ensena(&x.url, &x.titulo))
        .take(FILAS)
        .enumerate()
    {
        hay = true;
        let suyo = formato::dia(x.cuando);
        if suyo != dia {
            filas = filas.child(
                text(formato::mayuscula(&suyo))
                    .role("heading")
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .px(8.0)
                    .pt(if i == 0 { 0.0 } else { 14.0 })
                    .pb(4.0),
            );
            dia = suyo;
        }
        filas = filas.child(de_pagina(
            v,
            l,
            format!("visita-{i}"),
            &x.titulo,
            &x.url,
            Some((t!("Olvidar"), |n, url| n.libro.olvidar(url))),
        ));
    }
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(campo_de_filtro(v, l, t!("Buscar en el historial")))
        .child(if hay {
            filas
        } else {
            nada(l, t!("Nada de lo que has visto lleva eso."))
        })
}

fn marcadores(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    if n.libro.marcadores.is_empty() {
        return nada(
            l,
            t!("Marca una página con ⌘D, o con su señal en la barra, y la tendrás aquí."),
        );
    }
    let mut filas = lista("marcadores");
    let mut hay = false;
    for (i, m) in n
        .libro
        .marcadores
        .iter()
        .filter(|m| casa(v, &m.titulo, &m.url) && n.se_ensena(&m.url, &m.titulo))
        .take(FILAS)
        .enumerate()
    {
        hay = true;
        filas = filas.child(de_pagina(
            v,
            l,
            format!("marcador-{i}"),
            &m.titulo,
            &m.url,
            Some((t!("Quitar de Marcadores"), |n, url| {
                n.libro.marcadores.retain(|m| m.url != url);
            })),
        ));
    }
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(campo_de_filtro(v, l, t!("Buscar en Marcadores")))
        .child(if hay {
            filas
        } else {
            nada(l, t!("Ningún marcador lleva eso."))
        })
}

fn pestanas(v: &Ventana, l: &Lienzo) -> El {
    let mut filas = lista("todas-las-pestanas").gap(2.0);
    for (i, p) in v.pestanas.iter().enumerate() {
        filas = filas.child(una_pestana(v, l, p, i == v.elegida));
    }
    col().w_full().grow(1.0).min_h(0.0).child(filas).child(
        row().w_full().padding(12.0).child(
            Button::new(t!("Nueva pestaña"))
                .icon(&icons::MAS)
                .control_size(ControlSize::Large)
                .on_press(en(&v.clave, |n, c| n.otra_pestana(c, None)))
                .build(&l.k)
                .key("nueva-pestana")
                .w_full(),
        ),
    )
}

fn una_pestana(v: &Ventana, l: &Lienzo, p: &Pestana, elegida: bool) -> El {
    let (id, titulo) = (p.id, p.titulo());
    let fila = row()
        .key(format!("fila-{id}"))
        .w_full()
        .min_h(l.fila(48.0))
        .pr(4.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .child(
            col()
                .key(format!("ir-a-{id}"))
                .role("button")
                .checked(elegida)
                .label(crate::idioma::dicho(if p.en_blanco() {
                    titulo.clone()
                } else {
                    format!("{titulo} {}", libro::visible(p.url()))
                }))
                .grow(1.0)
                .min_w(0.0)
                .px(10.0)
                .py(4.0)
                .justify_center()
                .on_press(en(&v.clave, move |n, c| n.elegir(c, id)))
                .child(
                    text(titulo.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .children((!p.en_blanco()).then(|| dato(l, libro::visible(p.url())).truncate())),
        )
        .child(
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::GhostMuted)
                .dice(tf!("Cerrar «{titulo}»"))
                .on_press({
                    let clave = v.clave.clone();
                    move |n: &mut Nav, tx: &mut Tx| n.cerrar(Some(&clave), id, tx)
                })
                .build(&l.k)
                .key(format!("cerrar-{id}")),
        );
    if elegida {
        fila.fill(l.tk.fill[2])
    } else {
        fila.hover_fill(l.tk.fill[1])
    }
}

// ----------------------------------------------------------------------------------------------- ajustes

fn ajustes(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    let mut buscadores = row().w_full().gap(4.0).flex_wrap();
    for b in Buscador::TODOS {
        buscadores = buscadores.child(
            ficha(l, b.nombre(), n.libro.buscador == b)
                .key(b.nombre())
                .on_press(move |n: &mut Nav| n.libro.buscador = b),
        );
    }
    let titulo = |t: &'static str| {
        text(t)
            .role("heading")
            .font(l.k.ty.ui_medium)
            .color(l.tk.tinta[0])
            .pt(12.0)
    };
    let por_tor = n.por == Por::Tor;
    let mut cuerpo = lista("ajustes-del-navegador")
        .px(16.0)
        .gap(8.0)
        .child(titulo(t!("Buscar con")).pt(0.0))
        .child(buscadores)
        .child(dato(l, t!("Es a quien se manda lo que escribes en la barra si no es una dirección")).max_lines(0))
        .child(titulo(t!("Anuncios y rastreo")))
        .child(del_filtro(n, l))
        .child(
            dato(
                l,
                t!("Las listas son de EasyList y se descargan a este Mac cada cuatro días. No quitan muros de pago ni \
                 bloqueos"),
            )
            .max_lines(0),
        );
    if por_tor {
        return cuerpo.child(titulo(t!("Datos"))).child(
            dato(
                l,
                t!("Con la búsqueda privada no se guarda nada: no hay nada que borrar"),
            )
            .max_lines(0),
        )
        .child(titulo(t!("Identidad nueva")))
        .child(
            dato(
                l,
                t!("Cierra las pestañas y empieza de cero por otro camino de Tor: las webs no pueden saber que eres quien estaba antes. Las búsquedas también cambian"),
            )
            .max_lines(0),
        )
        .child(
            Button::new(t!("Cambiar de identidad"))
                .variant(ButtonVariant::Neutral)
                .on_press(|n: &mut Nav| n.pedir_identidad_nueva())
                .build(&l.k)
                .key("identidad-nueva"),
        );
    }
    cuerpo = cuerpo.child(titulo(t!("Datos"))).child(interruptor(
        l,
        t!("Recordar el historial"),
        t!("Solo en este Mac. De las ventanas privadas, nunca"),
        n.libro.recordar,
        |n| n.libro.recordar = !n.libro.recordar,
    ));
    let borrar = |que: &'static str, desde: Option<f64>| {
        Button::new(crate::idioma::dicho(que))
            .variant(ButtonVariant::Neutral)
            .on_press(en(&v.clave, move |n, c| n.borrar_datos(c, desde)))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "Borrar los datos de navegación: {}",
                que.to_lowercase()
            )))
            .key(que)
    };
    cuerpo
        .child(
            dato(
                l,
                t!("Borrar el historial, las sesiones abiertas y lo que guardan las webs. Los marcadores se quedan"),
            )
            .max_lines(0),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(borrar(t!("La última hora"), Some(3_600.0)))
                .child(borrar(t!("El último día"), Some(86_400.0)))
                .child(borrar(t!("Todo"), None)),
        )
}

// ------------------------------------------------------------------------------------------ la de inicio

/// Lo que hay en la de inicio deja sitio al agua del pie.
pub fn cabe_el_agua(n: &Nav, v: &Ventana) -> bool {
    n.por == Por::Tor
        || v.privada.is_some()
        || n.libro.marcadores.len().min(8) + n.libro.visitas.len().min(6) < 4
}

/// Lo que separa una tarjeta de otra.
const ENTRE: f32 = 14.0;

/// Cuántas tarjetas van en cada fila, lo que mide cada una y lo que ocupan todas.
fn reparto(v: &Ventana, l: &Lienzo) -> (usize, f32, f32) {
    /// Lo menos que mide una, y lo más que ocupan todas.
    const UNA: f32 = 160.0;
    const TODAS: f32 = 820.0;
    // Los márgenes de la página, los de la lista y el panel, si está abierto a un lado.
    let fuera = if l.compacto {
        26.0
    } else {
        66.0 + if v.panel.is_some() { PANEL + 8.0 } else { 0.0 }
    };
    let sitio = (l.ancho - fuera).clamp(UNA, TODAS).floor();
    let caben = (((sitio + ENTRE) / (UNA + ENTRE)) as usize).clamp(1, 4);
    let mide = ((sitio - ENTRE * (caben - 1) as f32) / caben as f32).floor();
    (caben, mide, sitio)
}

/// Una página marcada: su portada de puntos, cómo se llama y de qué sitio es.
fn tarjeta(n: &Nav, v: &Ventana, l: &Lienzo, i: usize, m: &Marcador, ancho: f32) -> El {
    let abre = m.url.clone();
    let titulo = if m.titulo.is_empty() {
        libro::visible(&m.url)
    } else {
        m.titulo.clone()
    };
    let clase = portadas::clase(&m.url, &titulo);
    let alto = (ancho * 9.0 / 16.0).round();
    let portada = quieta(
        l,
        crate::estampas::obra(clase, &titulo),
        &n.portadas.de(clase, &titulo),
        [ancho, alto],
        l.tk.r_card,
    );
    col()
        .key(format!("inicio-m-{i}"))
        .role("link")
        .label(crate::idioma::dicho(format!(
            "{titulo} {}",
            libro::visible(&m.url)
        )))
        .w(ancho)
        .gap(7.0)
        .hover_group()
        .press_scale(0.98)
        .on_press(en(&v.clave, move |n, c| {
            n.ir(c, &abre);
            if let Some(v) = n.de_mut(c) {
                v.panel = None;
            }
        }))
        .child(el().group_scale(1.03).child(portada))
        .child(
            col()
                .w_full()
                .px(2.0)
                .gap(1.0)
                .child(
                    text(titulo.clone())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .help_when_truncated(titulo),
                )
                .child(dato(l, direccion::sitio(&m.url).unwrap_or_default()).truncate()),
        )
}

/// El dibujo de una página nueva sin nada que listar.
fn solo(l: &Lienzo, icono: &'static rune::Icon) -> El {
    tramado_quieto(l, icono, 48.0, l.tk.tinta[0], (0.5, Agua::Marea))
}

/// Sin ninguna página: lo marcado y por donde se ha andado hace poco.
pub fn inicio(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    let caja = col()
        .key("inicio")
        .w_full()
        .h_full()
        .items_center()
        .px(if l.compacto { 12.0 } else { 24.0 })
        .pt(if l.compacto { 24.0 } else { 56.0 })
        .pb(24.0)
        .scroll(ScrollSpec::default());
    let (caben, mide, todas) = reparto(v, l);
    let columna = col().w(todas).gap(10.0);
    let titular = |t: &str| {
        text(t.to_owned())
            .role("heading")
            .font(l.k.ty.body_medium)
            .color(l.tk.tinta[0])
            .px(2.0)
            .wrap()
    };
    if n.por == Por::Tor || v.privada.is_some() {
        let (titulo, dice) = if n.por == Por::Tor {
            (
                t!("Vas por Tor"),
                t!(
                    "Cada web ve la dirección de otra persona de la red Tor, y no la tuya. Va más despacio, y \
                 algunas no dejan entrar así. Al cerrar no queda nada en este Mac."
                ),
            )
        } else {
            (
                t!("Ventana privada"),
                t!(
                    "Al cerrarla no queda nada de ella: ni el historial, ni las sesiones, ni lo que guarden las \
                 webs. Quien te da Internet y las webs que visites sí saben que has estado."
                ),
            )
        };
        let dibujo = solo(l, &icons::grande::PRIVADA);
        return super::vista::mensaje(l, dibujo, titulo, dice, None).key("inicio");
    }
    let mut columna = columna;
    let antes = n
        .libro
        .ultimas
        .iter()
        .filter(|url| n.se_ensena(url, ""))
        .count();
    let las_de_antes = (antes > 0).then(|| {
        Button::new(crate::idioma::dicho(if antes == 1 {
            t!("Volver a la página de la última vez").to_owned()
        } else {
            tf!("Volver a las {antes} pestañas de la última vez")
        }))
        .icon(&icons::RELOJ)
        .on_press(en(&v.clave, |n, c| n.abrir_las_de_antes(c)))
        .build(&l.k)
        .key("las-de-antes")
    });
    if n.libro.marcadores.is_empty() && n.libro.visitas.is_empty() {
        let dice = t!(
            "Lo que se pueda descargar de una página saldrá en «Descargar». Los anuncios y el rastreo se quedan \
                     fuera, y las páginas que marques te esperan aquí."
        );
        let titulo = t!("Escribe arriba adónde vas");
        let dibujo = solo(l, &icons::grande::LUPA);
        return super::vista::mensaje(l, dibujo, titulo, dice, las_de_antes).key("inicio");
    }
    columna = columna.children(las_de_antes.map(|b| row().pb(14.0).child(b)));
    if !n.libro.marcadores.is_empty() {
        let suyas = n.libro.marcadores.iter().take(8).enumerate();
        columna = columna.child(titular(t!("Marcadores"))).child(
            row()
                .w_full()
                .flex_wrap()
                .gap(ENTRE)
                .children(suyas.map(|(i, m)| tarjeta(n, v, l, i, m, mide))),
        );
    }
    let recientes: Vec<_> = n
        .libro
        .visitas
        .iter()
        .filter(|x| !n.libro.marcada(&x.url))
        .take(6)
        .collect();
    if !recientes.is_empty() {
        // Con sitio, en dos columnas: los renglones son cortos.
        let ancho = if caben > 2 {
            ((todas - ENTRE) / 2.0).floor()
        } else {
            todas
        };
        let suyas = recientes.into_iter().enumerate().map(|(i, x)| {
            el().w(ancho).child(de_pagina(
                v,
                l,
                format!("inicio-v-{i}"),
                &x.titulo,
                &x.url,
                None,
            ))
        });
        columna = columna
            .child(el().h(10.0))
            .child(titular(t!("Hace poco")))
            .child(row().w_full().flex_wrap().gaps(0.0, ENTRE).children(suyas));
    }
    caja.child(columna)
}
