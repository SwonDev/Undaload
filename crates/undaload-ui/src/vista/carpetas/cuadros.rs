//! Los cuadros de Compartir: lo que saldrá antes de que salga, y las invitaciones.

use crate::idioma::text;
use qrcode::{Color as Modulo, EcLevel, QrCode};
use rune::{Align, Color, El, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, Checkbox, TextInput};
use undaload_compartir::catalogo::Clases;
use undaload_compartir::filtro::Cuidado;
use undaload_engines::manager::carpetas::SIN_ENTRADA;
use undaload_engines::store::carpetas::{Con, Red};

use super::super::Lienzo;
use super::super::dialogos::{Partes, botones, cancelar, cerrar_y_ya, con_salida, hueco, pie};
use super::super::marea::olita;
use super::super::piezas::{DIANA, ayuda, dato, estado, letra_grande, principal};
use super::ficha::{
    HACE_FALTA, LO_NUEVO, SIN_LUGAR, SIN_TOR, a_medio_limpiar, ajuste, apartados, de_uno_solo,
    juntas, sin_limpiar, tres_datos,
};
use super::{cuantos, parrafo};
use crate::carpetas::taller::{Eleccion, Examen};
use crate::carpetas::{self, Cuadro, Plazo};
use crate::formato;
use crate::icons;
use crate::state::{Dialogo, State};
use crate::vista::dialogos::por_dentro;
use crate::vista::tira::{self, Cabida};

pub(in crate::vista) fn partes(s: &State, l: &Lienzo, c: &Cuadro) -> Partes {
    match c {
        Cuadro::Mirando(ruta) => (
            t!("Mirando la carpeta"),
            t!("Todavía no se comparte nada."),
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(olita(l))
                .child(nombre(l, &formato::ruta_visible(ruta)).shrink()),
            botones(l, None),
        ),
        Cuadro::Elegir {
            examen,
            elegido,
            seguro,
            a_la_vista,
            ver_apartados,
            haciendo,
        } => elegir(
            s,
            l,
            c,
            examen,
            elegido,
            (*seguro, *a_la_vista, *ver_apartados, *haciendo),
        ),
        Cuadro::Invitar {
            para,
            plazo,
            una_vez,
            haciendo,
            ..
        } => (
            t!("Invitar a alguien"),
            t!(
                "Una invitación para cada persona: así sabes quién se ha llevado qué y puedes retirar solo la \
             suya."
            ),
            col()
                .w_full()
                .gap(16.0)
                .child(para_quien(l, para, |s: &mut State| {
                    carpetas::crear_invitacion(s);
                }))
                .child(cuanto_vale(l, &Plazo::TODOS, *plazo))
                .child(ajuste(
                    l,
                    "una-vez",
                    t!("Para una sola vez"),
                    t!("Entra solo el primero que la use, y al llevárselo todo deja de valer"),
                    *una_vez,
                    |s| {
                        if let Some(Dialogo::Carpetas(Cuadro::Invitar { una_vez, .. })) =
                            &mut s.dialogo
                        {
                            *una_vez = !*una_vez;
                        }
                    },
                )),
            botones(
                l,
                Button::new(crate::idioma::dicho(if *haciendo {
                    t!("Creando")
                } else {
                    t!("Crear la invitación")
                }))
                .skin(principal(&l.k, &l.tk))
                .aria_disabled(*haciendo)
                .on_press(|s: &mut State| carpetas::crear_invitacion(s))
                .build(&l.k)
                .key("crear-invitacion"),
            ),
        ),
        Cuadro::Mandar {
            ruta,
            tamano,
            para,
            plazo,
            haciendo,
        } => mandar(l, ruta, *tamano, para, *plazo, *haciendo),
        Cuadro::Invitacion {
            enlace,
            copiado,
            qr,
            ..
        } => (
            t!("La invitación"),
            t!(
                "Mándasela por donde te fíes: quien la tenga, entra. Tu Mac tiene que estar encendido y con Undaload \
             abierta."
            ),
            col()
                .w_full()
                .gap(12.0)
                .child(la_invitacion(l, enlace))
                .child(parrafo(
                    l,
                    t!("La pega en Undaload, en su Mac, con «Abrir una invitación»."),
                ))
                .children(copiado.then(|| {
                    estado(
                        l,
                        &icons::HECHO,
                        t!("Copiada. En diez minutos se borra del portapapeles"),
                        l.tk.ok,
                    )
                }))
                .children(qr.then(|| como_qr(l, enlace)))
                .child(
                    row().child(
                        Button::new(crate::idioma::dicho(if *qr {
                            t!("Quitar el QR")
                        } else {
                            t!("Ver como QR")
                        }))
                        .variant(ButtonVariant::Ghost)
                        .control_size(rune_kit::ControlSize::Small)
                        .on_press(|s: &mut State| carpetas::alternar_qr(s))
                        .build(&l.k)
                        .key("invitacion-en-qr")
                        // Sin fondo, que empiece donde lo de encima.
                        .ml(-12.0),
                    ),
                ),
            con_salida(
                l,
                t!("Cerrar"),
                Button::new(t!("Copiar la invitación"))
                    .skin(principal(&l.k, &l.tk))
                    .on_press(|s: &mut State, tx: &mut Tx| carpetas::copiar(s, tx))
                    .build(&l.k)
                    .key("copiar-invitacion"),
            ),
        ),
        Cuadro::Abrir {
            texto,
            fallo,
            haciendo,
        } => (
            t!("Abrir una invitación"),
            t!(
                "Pega la que te han mandado. Al entrar solo se mira qué hay; no se descarga nada hasta que lo elijas."
            ),
            col()
                .w_full()
                .gap(8.0)
                .child(hueco(
                    l,
                    TextInput::new(texto)
                        .plain()
                        .label(t!("La invitación"))
                        .placeholder(ayuda(t!("undaload:carpeta/…")))
                        .width(None)
                        .on_edit(|s: &mut State| match &mut s.dialogo {
                            Some(Dialogo::Carpetas(Cuadro::Abrir { texto, .. })) => texto,
                            _ => &mut s.consulta,
                        })
                        .on_submit(|s: &mut State, _: &mut Tx| carpetas::entrar(s))
                        .build(&l.k)
                        .key("invitacion-recibida"),
                ))
                .child(match fallo {
                    Some(motivo) => estado(l, &icons::ALERTA, motivo.clone(), l.tk.warn),
                    None => parrafo(l, t!("Va por Tor: quien la comparte no ve tu dirección.")),
                })
                .child(
                    row().pt(4.0).child(
                        Button::new(t!("Leerla de una imagen…"))
                            .on_press(|_: &mut State, tx: &mut Tx| carpetas::elegir_codigo(tx))
                            .build(&l.k)
                            .key("leer-codigo"),
                    ),
                ),
            botones(
                l,
                Button::new(crate::idioma::dicho(if *haciendo {
                    t!("Entrando")
                } else {
                    t!("Ver qué hay")
                }))
                .skin(principal(&l.k, &l.tk))
                .aria_disabled(*haciendo || texto.text.trim().is_empty())
                .on_press(|s: &mut State| carpetas::entrar(s))
                .build(&l.k)
                .key("entrar-en-carpeta"),
            ),
        ),
        Cuadro::Quitar { nombre: n, .. } => (
            t!("¿Dejar de compartir esta carpeta?"),
            t!(
                "Se cortan las descargas en marcha y se borran sus claves y todas sus invitaciones: no vuelven a \
             valer. Tus archivos no se tocan."
            ),
            nombre(l, n),
            botones(
                l,
                Button::new(t!("Dejar de compartir"))
                    .skin(principal(&l.k, &l.tk))
                    .on_press(|s: &mut State| carpetas::quitar(s))
                    .build(&l.k)
                    .key("quitar-ya"),
            ),
        ),
        Cuadro::Retirar { nombre: n, .. } => (
            t!("¿Retirar esta invitación?"),
            t!(
                "Si está descargando algo, se corta ahora mismo. Lo que ya se ha llevado, lo tiene."
            ),
            nombre(l, n),
            botones(
                l,
                Button::new(t!("Retirar"))
                    .skin(principal(&l.k, &l.tk))
                    .on_press(|s: &mut State| carpetas::retirar(s))
                    .build(&l.k)
                    .key("retirar-ya"),
            ),
        ),
        Cuadro::ALaVista { .. } => (
            t!("¿Compartirla por tu conexión normal?"),
            t!(
                "Cualquiera que la descargue verá tu dirección de Internet, y con ella tu operador y más o menos \
             dónde vives."
            ),
            el(),
            con_salida(
                l,
                t!("Seguir por la VPN"),
                Button::new(t!("Que se vea mi dirección"))
                    .on_press(|s: &mut State| carpetas::a_la_vista(s))
                    .build(&l.k)
                    .key("que-se-vea"),
            ),
        ),
    }
}

/// Un archivo para una persona. Se dice lo mismo que de una carpeta: con quién, por dónde y qué se ve.
fn mandar(
    l: &Lienzo,
    ruta: &std::path::Path,
    tamano: u64,
    para: &rune::TextEdit,
    plazo: Plazo,
    haciendo: bool,
) -> Partes {
    let nombre_suyo = ruta
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let de_todos = ruta.to_path_buf();
    let cuerpo = col()
        .w_full()
        .gap(14.0)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(icon(&icons::DOCUMENTO, 22.0).color(l.tk.tinta[1]))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(nombre(l, &nombre_suyo))
                        .child(dato(l, formato::tamano(tamano))),
                ),
        )
        .child(para_quien(l, para, |s: &mut State| carpetas::mandar(s)))
        .child(cuanto_vale(l, &Plazo::CON_FIN, plazo))
        .child(juntas(l, de_uno_solo(l)))
        .child(parrafo(l, *HACE_FALTA))
        .children(sin_limpiar(l, Clases::de(&nombre_suyo)))
        .children(a_medio_limpiar(l, Clases::de(&nombre_suyo), true));
    let con_cualquiera = Button::new(t!("Con cualquiera…"))
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut State| {
            crate::runtime::compartir_con_cualquiera(s, de_todos.clone());
        })
        .build(&l.k)
        .label(t!("Compartirlo con cualquiera, por torrent o eD2k"))
        .key("con-cualquiera");
    let mandar = Button::new(crate::idioma::dicho(if haciendo {
        t!("Creando")
    } else {
        t!("Crear la invitación")
    }))
    .skin(principal(&l.k, &l.tk))
    .aria_disabled(haciendo)
    .on_press(|s: &mut State| carpetas::mandar(s))
    .build(&l.k)
    .key("mandar-ya");
    let pie = if l.compacto || letra_grande(l) {
        pie(l, vec![cancelar(l), con_cualquiera], mandar)
    } else {
        let suyos = botones(l, mandar);
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(con_cualquiera)
            .child(suyos.w(0.0).grow(1.0))
    };
    (
        t!("Enviar a alguien que está lejos"),
        t!("Se lo lleva de tu Mac: tiene que estar encendido y con Undaload abierta."),
        cuerpo,
        pie,
    )
}

/// Para quién es, dicho por la persona.
fn para_quien(l: &Lienzo, para: &rune::TextEdit, hacer: fn(&mut State)) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(etiqueta(l, t!("Para quién")))
        .child(hueco(
            l,
            TextInput::new(para)
                .plain()
                .label(t!("Para quién"))
                .placeholder(ayuda(t!("Un nombre que te diga algo")))
                .width(None)
                .on_edit(|s: &mut State| match &mut s.dialogo {
                    Some(Dialogo::Carpetas(
                        Cuadro::Invitar { para, .. } | Cuadro::Mandar { para, .. },
                    )) => para,
                    _ => &mut s.consulta,
                })
                .on_submit(move |s: &mut State, _: &mut Tx| hacer(s))
                .build(&l.k)
                .key("para-quien"),
        ))
        .child(parrafo(l, t!("Solo lo ves tú: no va en la invitación.")))
}

fn cuanto_vale(l: &Lienzo, plazos: &'static [Plazo], puesto: Plazo) -> El {
    let nombres: Vec<&str> = plazos.iter().map(|p| p.nombre()).collect();
    col()
        .w_full()
        .gap(6.0)
        .child(etiqueta(l, t!("Cuánto vale")))
        .child(
            tira::elegir(
                l,
                t!("Cuánto vale"),
                &nombres,
                None,
                plazos.iter().position(|p| *p == puesto),
                Cabida::Hasta(por_dentro(l)),
                move |s, i, _| {
                    if let Some(Dialogo::Carpetas(
                        Cuadro::Invitar { plazo, .. } | Cuadro::Mandar { plazo, .. },
                    )) = &mut s.dialogo
                    {
                        *plazo = plazos[i];
                    }
                },
            )
            .key("plazo"),
        )
}

fn etiqueta(l: &Lienzo, dice: &'static str) -> El {
    text(dice)
        .font(l.k.ty.text_small_medium)
        .color(l.tk.tinta[1])
}

fn nombre(l: &Lienzo, dice: &str) -> El {
    text(dice.to_owned())
        .font(l.k.ty.ui_medium)
        .color(l.tk.tinta[0])
        .wrap_anywhere()
        .max_lines(3)
}

/// Cambia algo de lo elegido.
fn elegido(s: &mut State, cambio: impl FnOnce(&mut Eleccion)) {
    if let Some(Dialogo::Carpetas(Cuadro::Elegir { elegido, .. })) = &mut s.dialogo {
        cambio(elegido);
    }
}

fn elegir(
    s: &State,
    l: &Lienzo,
    c: &Cuadro,
    examen: &Examen,
    e: &Eleccion,
    (seguro, a_la_vista, ver, haciendo): (bool, bool, bool, bool),
) -> Partes {
    let falta = carpetas::que_falta(c);
    let mut cuerpo = col().w_full().gap(4.0).child(
        row()
            .w_full()
            .gap(10.0)
            .items_center()
            .pb(6.0)
            .child(icon(&icons::CARPETA, 22.0).color(l.tk.tinta[1]))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(nombre(l, &examen.nombre))
                    .child(
                        dato(
                            l,
                            format!(
                                "{} · {}",
                                cuantos(
                                    examen.mirada.0.salen.len(),
                                    t!("archivo sale"),
                                    t!("archivos salen")
                                ),
                                formato::tamano(examen.bytes)
                            ),
                        )
                        .key("lo-que-saldra"),
                    ),
            ),
    );
    if let Cuidado::Nunca(motivo) = examen.cuidado {
        cuerpo = cuerpo.child(estado(
            l,
            &icons::ALERTA,
            tf!("{motivo}: no se comparte"),
            l.tk.warn,
        ));
        return (
            t!("Esta carpeta no se puede compartir"),
            t!("Elige otra, o una de las que tiene dentro."),
            cuerpo,
            cerrar_y_ya(l),
        );
    }
    let sin_ti = (examen.renombrados > 0).then(|| {
        cuantos(
            examen.renombrados,
            t!("nombre sale sin el tuyo"),
            t!("nombres salen sin el tuyo"),
        )
    });
    let se_quedan = examen.mirada.0.apartados.cuantos() > 0;
    if let Some(sin_ti) = sin_ti.clone().filter(|_| !se_quedan) {
        cuerpo = cuerpo.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(parrafo(l, sin_ti).grow(1.0))
                .child(
                    Button::new(crate::idioma::dicho(if ver {
                        t!("Ocultar")
                    } else {
                        t!("Ver cuáles")
                    }))
                    .variant(ButtonVariant::Ghost)
                    .on_press(alternar_nombres)
                    .build(&l.k)
                    .label(crate::idioma::dicho(if ver {
                        t!("Ocultar los nombres que cambian")
                    } else {
                        t!("Ver los nombres que cambian")
                    }))
                    .expanded(ver)
                    .key("ver-nombres"),
                ),
        );
    }
    if se_quedan {
        cuerpo = cuerpo.child(apartados(
            l,
            &examen.mirada.0.apartados,
            ver,
            sin_ti,
            alternar_nombres,
        ));
    }
    if ver && examen.renombrados > 0 {
        cuerpo = cuerpo.child(los_que_cambian(l, examen));
    }
    let clases = examen.mirada.0.clases;
    cuerpo = cuerpo.children(sin_limpiar(l, clases));
    let publica = e.con == Con::Cualquiera;
    cuerpo = cuerpo.child(
        tira::elegir(
            l,
            t!("Con quién se comparte"),
            &[t!("Con quien yo invite"), t!("Con cualquiera")],
            None,
            Some(usize::from(publica)),
            Cabida::Hasta(por_dentro(l)),
            |s, i, _| {
                elegido(s, |e| {
                    e.con = if i == 1 {
                        Con::Cualquiera
                    } else {
                        Con::Invitados
                    };
                });
            },
        )
        .mt(8.0)
        .mb(6.0)
        .key("con-quien"),
    );
    // Con una VPN para todo, no hay otra salida.
    let de_todo = s.preferencias.interfaz.as_str();
    let red = if de_todo.is_empty() {
        e.red.clone()
    } else {
        Red::Vpn(de_todo.to_owned())
    };
    let por = match (&red, examen.tuneles.as_slice()) {
        (Red::Vpn(cual), _) => Some(crate::la_vpn::dicha_de(s, cual)),
        (Red::LaVpn, [una]) => Some(una.dicho()),
        _ => None,
    };
    // Delante de lo demás: mientras sea así, lo que se elija debajo no cuenta.
    if publica && s.preferencias.torrents_por_proxy() {
        let motivo = formato::mayuscula(SIN_ENTRADA);
        cuerpo = cuerpo.child(estado(l, &icons::ALERTA, motivo, l.tk.warn).pb(6.0));
    }
    cuerpo = cuerpo.child(juntas(l, tres_datos(l, e.con, &red, por, e.ed2k)));
    if publica {
        cuerpo = cuerpo.children(por_donde(l, examen, e, de_todo.is_empty(), a_la_vista));
    } else {
        cuerpo = cuerpo.child(parrafo(l, *HACE_FALTA).pt(4.0));
    }
    cuerpo = cuerpo.child(el().h(4.0)).child(ajuste(
        l,
        "elegir-lo-nuevo",
        LO_NUEVO.0,
        LO_NUEVO.1,
        e.lo_nuevo,
        |s| {
            elegido(s, |e| e.lo_nuevo = !e.lo_nuevo);
        },
    ));
    if clases.fotos > 0 {
        cuerpo = cuerpo.child(ajuste(
            l,
            "elegir-sin-lugar",
            SIN_LUGAR.0,
            SIN_LUGAR.1,
            e.sin_lugar,
            |s| {
                elegido(s, |e| e.sin_lugar = !e.sin_lugar);
            },
        ));
        if !e.sin_lugar && examen.con_lugar > 0 {
            cuerpo = cuerpo.child(estado(
                l,
                &icons::ALERTA,
                tf!(
                    "{}. Ahí puede estar tu casa",
                    cuantos(
                        examen.con_lugar,
                        t!("foto o vídeo dice dónde se hizo"),
                        t!("fotos y vídeos dicen dónde se hicieron")
                    )
                ),
                l.tk.warn,
            ));
        }
    }
    cuerpo = cuerpo.children(a_medio_limpiar(l, clases, e.sin_lugar));
    if let Cuidado::DeTodo(motivo) = examen.cuidado {
        cuerpo = cuerpo.child(
            Checkbox::new(seguro)
                .label(t!("Sí, quiero compartirla entera"))
                .description(tf!("{motivo}: suele tener más de lo que uno recuerda"))
                .on_toggle(|s: &mut State| {
                    if let Some(Dialogo::Carpetas(Cuadro::Elegir { seguro, .. })) = &mut s.dialogo {
                        *seguro = !*seguro;
                    }
                })
                .build(&l.k)
                .min_h(DIANA)
                .pt(8.0)
                .key("entera"),
        );
    }
    // Lo que se elige no cabe siempre en la ventana; los botones no se van de ella.
    let cuerpo = col()
        .key("lo-elegido")
        .w_full()
        // Con cualquiera, el pie lleva un renglón más.
        .max_h((l.alto - if publica { 250.0 } else { 220.0 }).max(180.0))
        .scroll(rune::ScrollSpec::default())
        // Lo que sigue por debajo se ve irse; con todo a la vista, nada.
        .scroll_edge_fade(44.0)
        .child(cuerpo.pb(8.0));
    let dice = match (haciendo, publica) {
        (true, _) => t!("Compartiendo"),
        (false, false) => t!("Compartir en privado"),
        (false, true) => t!("Compartir con cualquiera"),
    };
    let pie = botones(
        l,
        Button::new(crate::idioma::dicho(dice))
            .skin(principal(&l.k, &l.tk))
            .aria_disabled(haciendo || falta.is_some())
            .on_press(|s: &mut State| carpetas::compartir(s))
            .build(&l.k)
            .key("compartir-la-carpeta"),
    );
    let pie = match falta {
        Some(motivo) => col()
            .w_full()
            .gap(8.0)
            .child(dato(l, motivo).align(Align::End).max_lines(0).w_full())
            .child(pie),
        None => pie,
    };
    (
        t!("Compartir una carpeta"),
        t!("Aún no ha salido nada. Tus archivos no se mueven ni se copian."),
        cuerpo,
        pie,
    )
}

fn alternar_nombres(s: &mut State) {
    if let Some(Dialogo::Carpetas(Cuadro::Elegir { ver_apartados, .. })) = &mut s.dialogo {
        *ver_apartados = !*ver_apartados;
    }
}

/// Cómo se llaman aquí y cómo los verá quien los reciba.
fn los_que_cambian(l: &Lienzo, examen: &Examen) -> El {
    let faltan = examen.renombrados.saturating_sub(examen.cambian.len());
    col()
        .key("los-que-cambian")
        .w_full()
        .py(6.0)
        .gap(1.0)
        .child(
            text(t!("Así los verá quien los reciba"))
                .font(l.k.ty.text_small_medium)
                .color(l.tk.tinta[1]),
        )
        .children(
            examen
                .cambian
                .iter()
                .map(|(aqui, fuera)| dato(l, tf!("«{aqui}» sale como «{fuera}»")).wrap_anywhere()),
        )
        .children((faltan > 0).then(|| dato(l, tf!("y {faltan} más"))))
}

/// La salida de una carpeta pública: por la VPN mientras no se diga otra cosa.
fn por_donde(
    l: &Lienzo,
    examen: &Examen,
    e: &Eleccion,
    se_puede_elegir: bool,
    a_la_vista: bool,
) -> Vec<El> {
    let mut piezas = Vec::new();
    if se_puede_elegir {
        let normal = e.red == Red::Normal;
        piezas.push(
            tira::elegir(
                l,
                t!("Por dónde sale"),
                &[t!("Por la VPN"), t!("Por mi conexión")],
                None,
                Some(usize::from(normal)),
                Cabida::Hasta(por_dentro(l)),
                |s, i, _| {
                    elegido(s, |e| {
                        e.red = if i == 1 { Red::Normal } else { Red::LaVpn };
                        e.ed2k = false;
                    });
                },
            )
            .mt(6.0)
            .key("por-donde"),
        );
        if normal {
            piezas.push(
                Checkbox::new(a_la_vista)
                    .label(t!("Que se vea mi dirección"))
                    .description(t!("Con ella se sabe tu operador y más o menos dónde vives"))
                    .on_toggle(|s: &mut State| {
                        if let Some(Dialogo::Carpetas(Cuadro::Elegir { a_la_vista, .. })) =
                            &mut s.dialogo
                        {
                            *a_la_vista = !*a_la_vista;
                        }
                    })
                    .build(&l.k)
                    .min_h(DIANA)
                    .pt(6.0)
                    .key("a-la-vista"),
            );
            piezas.push(
                Checkbox::new(e.ed2k)
                    .label(t!("También en eD2k y Kad"))
                    .on_toggle(|s: &mut State| elegido(s, |e| e.ed2k = !e.ed2k))
                    .build(&l.k)
                    .min_h(DIANA)
                    .pt(6.0)
                    .key("elegir-ed2k"),
            );
        } else if examen.tuneles.is_empty() {
            piezas.push(
                estado(
                    l,
                    &icons::ALERTA,
                    t!("Ahora no hay ninguna VPN conectada: esperará a que la haya"),
                    l.tk.warn,
                )
                .pt(4.0),
            );
        } else if examen.tuneles.len() > 1 {
            piezas.push(parrafo(l, t!("Hay varias VPN: al compartirla dirás cuál.")).pt(4.0));
        }
    }
    piezas.push(parrafo(l, *SIN_TOR).pt(4.0));
    piezas
}

/// La invitación a la vista: por dónde empieza y por dónde acaba. Entera no se enseña ni se dice: quien la viera,
/// entraría.
fn la_invitacion(l: &Lienzo, enlace: &str) -> El {
    let dicha = text(a_la_vista(enlace))
        .font(l.k.ty.ui)
        .color(l.tk.tinta[0])
        .a11y_hidden()
        .truncate();
    hueco(l, dicha)
        .key("la-invitacion")
        .role("group")
        .label(t!("La invitación, lista para copiar"))
}

/// `undaload:carpeta/AQcHBw…BwkJ`.
fn a_la_vista(enlace: &str) -> String {
    /// Con qué se reconoce de un vistazo la que se ha mandado.
    const DEL_FINAL: usize = 4;
    const DEL_PRINCIPIO: usize = 6;
    let desde = enlace.find('/').map_or(0, |i| i + 1);
    let letras: Vec<char> = enlace[desde..].chars().collect();
    if letras.len() <= DEL_PRINCIPIO + DEL_FINAL {
        return enlace.to_owned();
    }
    let [antes, despues] = [
        &letras[..DEL_PRINCIPIO],
        &letras[letras.len() - DEL_FINAL..],
    ]
    .map(|t| t.iter().collect::<String>());
    format!("{}{antes}…{despues}", &enlace[..desde])
}

/// Para quien la guarda como imagen. La cámara de un móvil no la entiende, así que no se enseña de entrada.
fn como_qr(l: &Lienzo, enlace: &str) -> El {
    col()
        .w_full()
        .gap(8.0)
        .items_center()
        .children(codigo(
            enlace,
            t!("QR de la invitación, para abrirla con Undaload"),
            2.5,
        ))
        .child(
            parrafo(
                l,
                t!("Para abrirla desde una imagen, con Undaload en otro Mac. La cámara de un móvil no la entiende."),
            )
            .w_full()
            .align(Align::Center),
        )
}

/// Un enlace como QR, con cada cuadrito de `punto`; `dicho` es cómo se llama para quien no lo ve. Siempre negro sobre
/// blanco, también en oscuro.
pub(in crate::vista) fn codigo(enlace: &str, dicho: &'static str, punto: f32) -> Option<El> {
    /// El margen en blanco que pide la norma, en cuadritos.
    const ALREDEDOR: f32 = 4.0;
    let margen = ALREDEDOR * punto;
    let qr = QrCode::with_error_correction_level(enlace.as_bytes(), EcLevel::M).ok()?;
    let lado = qr.width();
    let puntos = qr.to_colors();
    let mide = lado as f32 * punto + 2.0 * margen;
    let tinta = Color::srgb_u8(0, 0, 0);
    let mut placa = el()
        .key("codigo-invitacion")
        .size(mide, mide)
        .radius(10.0)
        .fill(Color::srgb_u8(255, 255, 255))
        .role("img")
        .label(crate::idioma::dicho(dicho));
    for (y, renglon) in puntos.chunks(lado).enumerate() {
        let mut x = 0;
        // Cada tira de puntos seguidos es una sola pieza.
        while x < lado {
            if renglon[x] == Modulo::Light {
                x += 1;
                continue;
            }
            let largo = renglon[x..]
                .iter()
                .take_while(|m| **m == Modulo::Dark)
                .count();
            placa = placa.child(
                el().absolute(margen + x as f32 * punto, margen + y as f32 * punto)
                    // Un pelo más ancho: sin él se ven rayas entre piezas al ampliar.
                    .size(largo as f32 * punto + 0.2, punto + 0.2)
                    .fill(tinta),
            );
            x += largo;
        }
    }
    Some(placa)
}

#[cfg(test)]
mod tests {
    #[test]
    fn cualquier_invitacion_cabe_en_un_codigo_y_la_descripcion_no_la_dice() {
        let enlace = undaload_compartir::invitacion::Invitacion::nueva(
            [255; 32],
            undaload_compartir::invitacion::Secreto([255; 32]),
        )
        .enlace();
        assert!(super::codigo(&enlace, "QR", 2.5).is_some());
        assert!(super::codigo(&"x".repeat(5_000), "QR", 2.5).is_none());
        // A la vista, lo justo para reconocerla.
        let se_ve = super::a_la_vista(&enlace);
        assert!(se_ve.starts_with("undaload:carpeta/") && se_ve.contains('…'));
        assert!(se_ve.chars().count() < 32, "{se_ve}");
        assert_eq!(
            super::a_la_vista("undaload:carpeta/corta"),
            "undaload:carpeta/corta"
        );
    }
}
