//! Una carpeta por dentro.

use std::collections::BTreeMap;

use crate::idioma::text;
use rune::{El, Icon, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Progress, Switch};
use undaload_compartir::catalogo::Clases;
use undaload_compartir::invitacion::{Usos, ahora};
use undaload_engines::store::carpetas::{Con, Invitacion, Red};

use super::super::Lienzo;
use super::super::bloques::{DENTRO, ENTRE, bloque, con_boton, superficie, titulado};
use super::super::piezas::{
    DIANA, barra_de_ficha, casilla, dato, estado, ficha_con_barra, linea, margen, principal,
};
use super::{Peso, cuantos, llegada, marcha, parrafo};
use crate::carpetas::taller::{DeOtro, Llegada, Marcha, Suya};
use crate::carpetas::{self, Cuadro};
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::state::{Dialogo, State, Tono};
use crate::vista::piezas::Dice as _;

/// ¿Entra alguien con ella?
pub(crate) fn vale(i: &Invitacion) -> bool {
    i.retirada.is_none() && i.caduca.is_none_or(|c| ahora() < c)
}

/// Cuándo se llevó su archivo la persona a la que se le mandó.
pub(super) fn entregada(c: &Suya) -> Option<u64> {
    c.ficha.solo.as_ref()?;
    c.invitaciones.iter().find_map(|(i, _)| i.entregada)
}

/// Uno de los tres datos: su icono, la pregunta en pequeño y la respuesta debajo.
pub(super) fn respuesta(
    l: &Lienzo,
    dibujo: &'static Icon,
    pregunta: &str,
    dicho: impl Into<String>,
) -> El {
    let textos = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(
            text(pregunta.to_owned())
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[2]),
        )
        .child(
            text(dicho.into())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .wrap(),
        );
    row()
        .w_full()
        .py(l.aire(9.0))
        .gap(12.0)
        .items_start()
        .child(el().pt(2.0).child(icon(dibujo, 20.0).color(l.tk.tinta[1])))
        .child(textos)
}

/// Varias filas en una superficie, con su raya entre una y otra.
pub(super) fn juntas(l: &Lienzo, filas: impl IntoIterator<Item = El>) -> El {
    filas
        .into_iter()
        .enumerate()
        .fold(superficie(l), |caja, (i, fila)| {
            caja.children((i > 0).then(|| linea(l))).child(fila)
        })
}

/// Los tres datos de una elección, los mismos al elegir que después.
pub(super) fn tres_datos(
    l: &Lienzo,
    con: Con,
    red: &Red,
    por: Option<&str>,
    ed2k: bool,
) -> [El; 3] {
    let (quien, donde, se_ve) = match (con, red) {
        (Con::Invitados, _) => (
            t!("Quien tenga una invitación tuya. Cada una se puede retirar.").to_owned(),
            t!("Por la red Tor, cifrado de tu Mac al suyo: por el camino nadie puede leerlo.").to_owned(),
            t!("Que usas Tor, que oculta tu dirección, la suya y lo que le mandas. Aún está a prueba. Si te juegas algo, \
             no lo uses.")
                .to_owned(),
        ),
        (Con::Cualquiera, Red::Normal) => (
            if ed2k {
                t!("Cualquiera que tenga el enlace, o que busque sus nombres en eD2k.").to_owned()
            } else {
                t!("Cualquiera que tenga el enlace o lo encuentre.").to_owned()
            },
            t!("Por torrent y tu conexión de siempre.").to_owned(),
            t!("Tu dirección de Internet y los nombres de los archivos.").to_owned(),
        ),
        (Con::Cualquiera, _) => (
            t!("Cualquiera que tenga el enlace o lo encuentre.").to_owned(),
            match por {
                Some(cual) => tf!("Por torrent, solo por tu VPN ({cual}). Si se cae, se para."),
                None => t!("Por torrent, solo por tu VPN. Si se cae, se para.").to_owned(),
            },
            t!("La dirección de la VPN y los nombres de los archivos. La tuya, no.").to_owned(),
        ),
    };
    [
        respuesta(l, &icons::PERSONA, t!("Con quién"), quien),
        respuesta(l, &icons::RED, t!("Por dónde va"; "el camino"), donde),
        respuesta(l, &icons::MUNDO, t!("Qué se ve desde fuera"), se_ve),
    ]
}

/// Los mismos tres, de un archivo para una persona.
pub(super) fn de_uno_solo(l: &Lienzo) -> [El; 3] {
    let [_, donde, se_ve] = tres_datos(l, Con::Invitados, &Red::LaVpn, None, false);
    let quien = t!("Con el primero que use la invitación, una sola vez.");
    [
        respuesta(l, &icons::PERSONA, t!("Con quién"), quien),
        donde,
        se_ve,
    ]
}

textos! { /// Qué necesita quien la recibe, y qué hacer si no lo tiene. Va antes de crear nada.
pub(super) const HACE_FALTA: &str = t!("Quien la reciba necesita Undaload en su Mac. Si no lo tiene, «Con cualquiera» \
     da un enlace que abre cualquier programa de torrents, también en Windows. Ese va sin invitación: lo puede descargar \
     quien lo encuentre."); }

textos! { /// Por qué no hay torrent por Tor. Va donde alguien lo buscaría: al elegir con cualquiera.
pub(super) const SIN_TOR: &str = t!("Un torrent no puede ir por Tor: el programa le dice a los demás tu dirección \
     por otro lado, y el Proyecto Tor pide que no se haga porque ahoga su red. Para que no se vea tu dirección, \
     compártela con invitación."); }

fn columna(l: &Lienzo, solo: bool, nombre: &str, clave: String, dentro: El) -> El {
    let entero = nombre.to_owned();
    ficha_con_barra(
        l,
        |l| {
            barra_de_ficha(
                l,
                entero.clone(),
                entero,
                solo.then_some(t!("Volver a la lista")),
                |s, _| carpetas::mirar(s, None),
            )
        },
        dentro
            .key(clave)
            .w_full()
            .px(if solo { margen(l) } else { 22.0 })
            .pb(28.0)
            .scroll(rune::ScrollSpec::default()),
    )
    .key("ficha-carpeta")
}

pub(super) fn suya(s: &State, l: &Lienzo, c: &Suya, solo: bool) -> El {
    let id = c.ficha.id;
    let (que, peso) = marcha(c);
    let como = bloque(
        l,
        t!("Cómo se comparte"),
        if c.ficha.solo.is_some() {
            de_uno_solo(l)
        } else {
            tres_datos(
                l,
                c.ficha.con,
                &c.ficha.red,
                c.por.as_deref().map(|p| crate::la_vpn::dicha_de(s, p)),
                c.ficha.ed2k,
            )
        },
    )
    .key("como");
    let invitados = c.ficha.con == Con::Invitados;
    let con_quien = if invitados {
        invitaciones(s, l, c)
    } else {
        enlaces(s, l, c)
    }
    .key("con-quien");
    // Con alguna en marcha se viene a ver quién entra y qué se lleva, y debajo de lo otro quedaba cortado.
    let delante = invitados && s.carpetas.invitados_delante;
    let mut dentro = col()
        .gap(ENTRE)
        .child(
            col()
                .w_full()
                .key("ahora-mismo")
                .child(cabeza(l, c, que, peso).key("cabeza"))
                .children(apuro(s, l, c).map(|a| a.key("apuro"))),
        )
        .children(if delante {
            [con_quien, como]
        } else {
            [como, con_quien]
        });
    // De un archivo suelto ya se sabe qué sale.
    if c.ficha.solo.is_none() {
        dentro = dentro
            .child(lo_que_sale(s, l, c).key("lo-que-sale"))
            .child(como_se_comparte(s, l, c).key("ajustes-carpeta"));
    }
    let en_disco = match &c.ficha.solo {
        Some(solo) => c.ficha.ruta.join(solo),
        None => c.ficha.ruta.clone(),
    };
    let nombre = c.ficha.nombre.clone();
    dentro = dentro.child(
        row()
            .key("al-final")
            .w_full()
            .gap(8.0)
            .flex_wrap()
            .child(en_el_finder(l, en_disco))
            .child(
                Button::new(crate::idioma::dicho(if entregada(c).is_some() {
                    t!("Quitar de la lista…")
                } else {
                    t!("Dejar de compartir…")
                }))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| {
                    s.abrir(Dialogo::Carpetas(Cuadro::Quitar {
                        id,
                        nombre: nombre.clone(),
                    }));
                })
                .build(&l.k)
                .key("quitar-carpeta"),
            ),
    );
    columna(
        l,
        solo,
        &c.ficha.nombre,
        format!("carpeta-abierta-{id}"),
        dentro,
    )
}

fn en_el_finder(l: &Lienzo, ruta: std::path::PathBuf) -> El {
    Button::new(t!("Ver en el Finder"))
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            crate::entregar::senalar_carpeta(s, &ruta, tx);
        })
        .build(&l.k)
        .key("ver-carpeta")
}

/// Lo primero: qué pasa ahora y el botón de parar.
fn cabeza(l: &Lienzo, c: &Suya, que: String, peso: Peso) -> El {
    let (id, parada) = (c.ficha.id, c.ficha.parada);
    let mut debajo = Vec::new();
    if c.marcha == Marcha::EnMarcha && c.gente > 0 {
        debajo.push(cuantos(
            c.gente,
            t!("persona dentro"),
            t!("personas dentro"),
        ));
        debajo.push(formato::velocidad(c.sube));
    }
    let dado = (c.ficha.dado > 0).then(|| tf!("{} dados en total", formato::tamano(c.ficha.dado)));
    let espera = matches!(c.marcha, Marcha::Entrando(_) | Marcha::Anunciando);
    if espera {
        debajo.push(t!("Tor tarda un poco: de unos segundos a un par de minutos").to_owned());
    }
    // Neutro: el lleno de esta pantalla es «Compartir una carpeta», que sigue al lado.
    let boton = Button::new(crate::idioma::dicho(if parada {
        t!("Seguir"; "lo que está parado")
    } else {
        t!("Parar")
    }));
    let mut caja = col().w_full().gap(8.0).pb(10.0).child(
        row()
            .key("que-pasa")
            .w_full()
            .gap(12.0)
            .items_center()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(que)
                            .font(l.k.ty.body_medium)
                            .color(if peso == Peso::Pide {
                                l.tk.warn
                            } else {
                                l.tk.tinta[0]
                            })
                            .wrap()
                            .key("marcha-carpeta"),
                    )
                    .children(
                        (!debajo.is_empty())
                            .then(|| parrafo(l, debajo.join(" · ")).w_full().key("ahora")),
                    )
                    .children(dado.map(|d| dato(l, d).key("dado"))),
            )
            // Lo entregado no se para ni se sigue.
            .children(entregada(c).is_none().then(|| {
                boton
                    .on_press(move |s: &mut State| {
                        carpetas::cambiar(s, id, move |c| c.parada = !parada);
                    })
                    .build(&l.k)
                    .key("parar-esta")
            })),
    );
    let avance = match c.marcha {
        Marcha::Entrando(n) => Some(f32::from(n) / 100.0),
        Marcha::Preparando(van, de) if de > 0 => Some(van as f32 / de as f32),
        _ => None,
    };
    if let Some(avance) = avance {
        caja = caja.child(
            Progress::new(Some(avance))
                .height(3.0)
                .color(l.tk.accent_fill)
                .build(&l.k)
                .key("avance")
                .label(t!("Avance")),
        );
    }
    caja
}

/// Lo que necesita que la persona haga algo, con su salida al lado.
fn apuro(s: &State, l: &Lienzo, c: &Suya) -> Option<El> {
    let id = c.ficha.id;
    let boton = |clave: &'static str, dice: String, hacer: Box<dyn Fn(&mut State)>| {
        Button::new(crate::idioma::dicho(dice))
            .on_press(move |s: &mut State| hacer(s))
            .build(&l.k)
            .key(clave)
    };
    let (dicho, salidas): (String, Vec<El>) = match &c.marcha {
        _ if c.esperan > 0 => (
            tf!(
                "{} de aquí hasta que lo digas.",
                cuantos(c.esperan, t!("archivo nuevo no sale"), t!("archivos nuevos no salen"))
            ),
            vec![boton(
                "dejar-salir",
                (if c.esperan == 1 { t!("Dejar que salga") } else { t!("Dejar que salgan") }).to_owned(),
                Box::new(move |s| carpetas::dejar_salir(s, id)),
            )],
        ),
        Marcha::SinVpn => (
            t!("No hay ninguna VPN conectada, y esta carpeta solo sale por una: así nadie ve tu dirección. \
             Conéctala y seguirá sola.")
                .to_owned(),
            vec![boton(
                "por-la-normal",
                t!("Usar mi conexión normal…").to_owned(),
                Box::new(move |s| carpetas::elegir_red(s, id, Red::Normal)),
            )],
        ),
        Marcha::VpnCaida(cual) => (
            tf!(
                "Salía por {} y ha dejado de estar. No se ha enviado nada por tu conexión normal; en \
                 cuanto vuelva, sigue sola.",
                if cual.is_empty() { t!("tu VPN") } else { crate::la_vpn::dicha_de(s, cual) }
            ),
            Vec::new(),
        ),
        Marcha::ElegirVpn(hay) => (
            t!("Hay más de una conexión de este tipo. ¿Por cuál sale esta carpeta?").to_owned(),
            hay.iter()
                .map(|cual| {
                    let suya = crate::carpetas::taller::sena_de(cual);
                    Button::new(crate::idioma::dicho(cual.dicho().to_owned()))
                        .on_press(move |s: &mut State| {
                            carpetas::elegir_red(s, id, Red::Vpn(suya.clone()));
                        })
                        .build(&l.k)
                        .key(format!("vpn-{}", cual.interfaz))
                })
                .collect(),
        ),
        Marcha::NoEsta => (
            tf!(
                "Estaba en {}. Si la has movido, deja de compartirla y elige la de ahora.",
                formato::ruta_visible(&c.ficha.ruta)
            ),
            Vec::new(),
        ),
        Marcha::DiscoFuera(_) => (
            t!("Cuando el disco vuelva, se sigue compartiendo sin que hagas nada.").to_owned(),
            Vec::new(),
        ),
        Marcha::SinInvitados if entregada(c).is_some() => return None,
        Marcha::SinInvitados if c.ficha.solo.is_some() => (
            t!("La invitación ha caducado o la has retirado. Para mandarlo otra vez, elígelo de nuevo.").to_owned(),
            Vec::new(),
        ),
        Marcha::SinInvitados => (
            t!("Las que había han caducado o las has retirado.").to_owned(),
            Vec::new(),
        ),
        _ => return None,
    };
    Some(
        col()
            .w_full()
            .gap(10.0)
            .py(12.0)
            .px(DENTRO)
            .radius(l.tk.r_card)
            .fill(l.tk.fill[1])
            .child(text(dicho).font(l.k.ty.ui).color(l.tk.tinta[0]).wrap())
            .children((!salidas.is_empty()).then(|| row().gap(8.0).flex_wrap().children(salidas)))
            .key("apuro-carpeta"),
    )
}

fn invitaciones(s: &State, l: &Lienzo, c: &Suya) -> El {
    let id = c.ficha.id;
    // Un archivo suelto es para una persona: para otra, se manda otra vez.
    let boton = c.ficha.solo.is_none().then(|| {
        Button::new(t!("Invitar a alguien"))
            .on_press(move |s: &mut State| carpetas::invitar(s, id))
            .build(&l.k)
            .key("invitar")
    });
    let caja = if c.invitaciones.is_empty() {
        superficie(l).child(parrafo(l, t!("Aún no hay ninguna: sin ella no entra nadie.")).py(12.0))
    } else {
        juntas(
            l,
            c.invitaciones
                .iter()
                .map(|(i, dentro)| una_invitacion(s, l, i, *dentro, c.salen)),
        )
    };
    let titulo = if c.ficha.solo.is_some() {
        t!("La invitación")
    } else {
        t!("Invitaciones")
    };
    con_boton(l, titulo, boton, caja)
}

pub(crate) fn nombre_de(i: &Invitacion) -> String {
    if i.nombre.is_empty() {
        tf!("Invitación del {}", formato::dia(i.creada))
    } else {
        i.nombre.clone()
    }
}

/// Los archivos que se ha llevado una invitación, lo último primero.
fn llevado(l: &Lienzo, invitacion: i64, enteros: usize, suyos: &[(String, i64)]) -> El {
    let faltan = enteros.saturating_sub(suyos.len());
    col()
        .key(format!("llevado-{invitacion}"))
        .role("list")
        .label(t!("Lo que se ha llevado"))
        .w_full()
        .pt(4.0)
        .gap(2.0)
        .children(suyos.iter().map(|(ruta, cuando)| {
            // Dentro de una carpeta, lo que los distingue es el final.
            let nombre = ruta.rsplit('/').next().unwrap_or(ruta);
            row()
                .role("listitem")
                .w_full()
                .gap(10.0)
                .child(
                    text(nombre.to_owned())
                        .label(crate::idioma::dicho(ruta.clone()))
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[1])
                        .truncate()
                        .help_when_truncated(ruta.clone())
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(dato(l, formato::dia(*cuando)))
        }))
        .children((faltan > 0).then(|| {
            dato(
                l,
                tf!("Y {} antes", cuantos(faltan, t!("archivo"), t!("archivos"))),
            )
        }))
}

/// Qué parte se ha llevado de lo que hay ahora, y lo que le falta.
fn cuanto_lleva(i: &Invitacion, hay: usize) -> String {
    let cifra = |n: usize| formato::cantidad(n as u64);
    let (lleva, pesa) = (cifra(i.enteros), formato::tamano(i.bytes));
    // Recién abierta la app aún no se sabe cuántos hay.
    match hay.checked_sub(i.enteros).filter(|_| hay > 0) {
        Some(0) => tf!(
            "Se lo ha llevado todo: {} ({pesa})",
            cuantos(hay, t!("archivo"), t!("archivos"))
        ),
        // A quien ya no puede entrar no le falta nada.
        Some(_) if !vale(i) => tf!("Se ha llevado {lleva} de {} archivos ({pesa})", cifra(hay)),
        Some(faltan) => tf!(
            "Se ha llevado {lleva} de {} archivos ({pesa}). Le faltan {}",
            cifra(hay),
            cifra(faltan)
        ),
        // Se han quitado algunos después: la parte ya no se sabe.
        None => tf!(
            "Se ha llevado {} ({pesa})",
            cuantos(i.enteros, t!("archivo"), t!("archivos"))
        ),
    }
}

fn una_invitacion(s: &State, l: &Lienzo, i: &Invitacion, dentro: u32, hay: usize) -> El {
    let nombre = nombre_de(i);
    let vale = vale(i);
    let (carpeta, invitacion) = (i.carpeta, i.id);
    let uso = match i.visto {
        _ if dentro > 0 => t!("Dentro ahora").to_owned(),
        Some(cuando) => tf!("Entró el {}", formato::dia(cuando.cast_signed())),
        None => t!("Sin usar").to_owned(),
    };
    let mut dicho = vec![uso];
    if vale && i.usos != Usos::Muchos {
        dicho.push(t!("vale una vez").to_owned());
    }
    let llevado_ya = (i.bytes > 0).then(|| parrafo(l, cuanto_lleva(i, hay)));
    let plazo = match (i.retirada, i.caduca) {
        _ if i.entregada.is_some() => t!("Era para una vez: ya no vale").to_owned(),
        (Some(cuando), _) => tf!("Retirada el {}", formato::dia(cuando.cast_signed())),
        (None, Some(c)) if !vale => tf!("Caducó el {}", formato::dia(c.cast_signed())),
        (None, Some(c)) => tf!("Vale hasta el {}", formato::dia(c.cast_signed())),
        (None, None) => t!("Sin fecha de fin").to_owned(),
    };
    // Con lo que se ha llevado en medio, el plazo va con el uso: si no, los botones se van un renglón más abajo.
    let uso = dicho.join(", ");
    let (uso, plazo) = if llevado_ya.is_some() {
        (format!("{uso} · {}", formato::minuscula(&plazo)), None)
    } else {
        (uso, Some(plazo))
    };
    let botones = vale.then(|| {
        let quien = nombre.clone();
        IconButton::new(&icons::QUITAR)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(rune_kit::ControlSize::Large)
            .dice(tf!("Retirar la invitación de {nombre}"))
            .on_press(move |s: &mut State| {
                s.abrir(Dialogo::Carpetas(Cuadro::Retirar {
                    carpeta,
                    invitacion,
                    nombre: quien.clone(),
                }));
            })
            .build(&l.k)
            .key(format!("retirar-{invitacion}"))
    });
    let tinta = if vale { l.tk.tinta[0] } else { l.tk.tinta[2] };
    let abierto = s
        .carpetas
        .llevado
        .as_ref()
        .filter(|(id, _)| *id == invitacion)
        .map(|(_, suyos)| suyos.as_slice());
    let ensenarla = vale.then(|| {
        Button::new(t!("Ver la invitación"))
            .control_size(rune_kit::ControlSize::Small)
            .on_press(move |s: &mut State| {
                carpetas::ensenar_invitacion(s, carpeta, invitacion);
            })
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Ver la invitación de {nombre}")))
            .key(format!("ver-invitacion-{invitacion}"))
    });
    let sin_ella = ensenarla.is_none();
    let ver = (i.enteros > 0).then(|| {
        let (dicho, de) = if abierto.is_some() {
            (t!("Ocultar"), t!("Ocultar lo que se ha llevado"))
        } else {
            (t!("Ver qué"), t!("Ver qué se ha llevado"))
        };
        let boton = Button::new(crate::idioma::dicho(dicho))
            .variant(rune_kit::ButtonVariant::Ghost)
            .control_size(rune_kit::ControlSize::Small)
            .on_press(move |s: &mut State| carpetas::alternar_llevado(s, invitacion))
            .build(&l.k)
            .label(crate::idioma::dicho(format!("{de} {nombre}")))
            .key(format!("llevado-de-{invitacion}"));
        // Sin fondo y el primero, que empiece donde el texto.
        if sin_ella { boton.ml(-12.0) } else { boton }
    });
    let debajo = (ensenarla.is_some() || ver.is_some()).then(|| {
        row()
            .pt(4.0)
            .gap(4.0)
            .flex_wrap()
            .children(ensenarla)
            .children(ver)
    });
    let fila = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(nombre).font(l.k.ty.ui).color(tinta).truncate())
                .child(parrafo(l, uso))
                .children(llevado_ya)
                .children(plazo.map(|p| dato(l, p)))
                .children(debajo),
        )
        .children(botones);
    col()
        .key(format!("invitacion-{invitacion}"))
        .on_secondary_press(menus::al_pulsar(Sobre::Invitacion(carpeta, invitacion)))
        .w_full()
        .py(9.0)
        .child(fila)
        .children(abierto.map(|suyos| llevado(l, invitacion, i.enteros, suyos)))
}

fn enlaces(s: &State, l: &Lienzo, c: &Suya) -> El {
    /// Una carpeta con cientos de carpetas dentro no cabe en una ficha.
    const A_LA_VISTA: usize = 40;
    let id = c.ficha.id;
    let titulada = |caja: El| titulado(l, t!("Enlaces"), caja);
    let mut caja = superficie(l)
        .py(10.0)
        .child(
            parrafo(
                l,
                t!("Cada carpeta de dentro y cada archivo suelto tienen el suyo. Si cambias algo, solo cambia \
                 el enlace de lo que has cambiado."),
            )
            .pb(4.0),
        );
    if c.torrents.is_empty() {
        caja = caja.child(dato(l, t!("Saldrán aquí cuando esté en marcha.")));
    }
    for t in c.torrents.iter().take(A_LA_VISTA) {
        let (magnet, nombre) = (t.magnet(), t.nombre.clone());
        caja = caja.child(
            row()
                .key(format!("enlace-{}", t.infohash))
                .w_full()
                .py(6.0)
                .gap(10.0)
                .items_center()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text(t.nombre.clone())
                                .font(l.k.ty.ui)
                                .color(l.tk.tinta[0])
                                .truncate()
                                .help_when_truncated(t.nombre.clone()),
                        )
                        .child(dato(
                            l,
                            format!(
                                "{} · {}",
                                cuantos(t.archivos, t!("archivo"), t!("archivos")),
                                formato::tamano(t.bytes)
                            ),
                        )),
                )
                .child(
                    IconButton::new(&icons::COPIAR)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(rune_kit::ControlSize::Large)
                        .dice_corto(t!("Copiar el enlace"), tf!("Copiar el enlace de {nombre}"))
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            tx.copy(magnet.clone());
                            s.avisar(Tono::Bien, t!("Enlace copiado"));
                        })
                        .build(&l.k),
                ),
        );
    }
    if c.torrents.len() > A_LA_VISTA {
        caja = caja.child(dato(l, tf!("Y {} más", c.torrents.len() - A_LA_VISTA)));
    }
    if let Some(motivo) = &c.aviso_ed2k {
        caja =
            caja.child(estado(l, &icons::ALERTA, tf!("En eD2k no: {motivo}"), l.tk.warn).pt(6.0));
    }
    // Lo que pasa y su salida ya están dichos arriba: aquí no hay otra que elegir.
    if s.preferencias.torrents_por_proxy() {
        return titulada(caja);
    }
    let por_todo = !s.preferencias.interfaz.is_empty();
    if por_todo {
        return titulada(
            caja.child(
                parrafo(
                    l,
                    t!("Has dicho que todo lo de Undaload salga solo por la VPN: esta carpeta también."),
                )
                .pt(8.0),
            ),
        );
    }
    let normal = c.ficha.red == Red::Normal;
    // Un botón y no dos opciones: la conexión normal se pregunta antes, y una opción se elige con solo pasar por
    // ella con las flechas. Sin VPN ya se ofrece arriba, con lo que pasa.
    let otra = if normal {
        Some((t!("Volver a la VPN"), Red::LaVpn))
    } else {
        (c.marcha != Marcha::SinVpn).then_some((t!("Usar mi conexión normal…"), Red::Normal))
    };
    if let Some((dice, red)) = otra {
        caja = caja.child(
            row().pt(12.0).child(
                Button::new(crate::idioma::dicho(dice))
                    .on_press(move |s: &mut State| carpetas::elegir_red(s, id, red.clone()))
                    .build(&l.k)
                    .key("red-de-la-carpeta"),
            ),
        );
    }
    if normal {
        let puesto = c.ficha.ed2k;
        caja = caja.child(
            casilla(puesto, t!("También en eD2k y Kad"))
                .description(t!(
                    "Ahí la encuentra cualquiera que busque los nombres de los archivos"
                ))
                .on_toggle(move |s: &mut State| carpetas::cambiar(s, id, move |c| c.ed2k = !puesto))
                .build(&l.k)
                .min_h(DIANA)
                .pt(10.0)
                .key("carpeta-en-ed2k"),
        );
    }
    titulada(caja.child(parrafo(l, *SIN_TOR).pt(10.0)))
}

/// Qué sale y qué se queda, con sus motivos.
fn lo_que_sale(s: &State, l: &Lienzo, c: &Suya) -> El {
    let mut dicho = vec![
        cuantos(c.salen, t!("archivo"), t!("archivos")),
        formato::tamano(c.bytes),
    ];
    if c.con_lugar > 0 {
        dicho.push(if c.ficha.sin_lugar {
            cuantos(
                c.con_lugar,
                t!("foto sale sin su lugar"),
                t!("fotos salen sin su lugar"),
            )
        } else {
            cuantos(
                c.con_lugar,
                t!("foto dice dónde se hizo"),
                t!("fotos dicen dónde se hicieron"),
            )
        });
    }
    let mut caja = superficie(l).py(10.0).child(
        text(dicho.join(" · "))
            .font(l.k.ty.ui)
            .color(l.tk.tinta[0])
            .wrap(),
    );
    if c.mirada.0.no_cabe {
        caja = caja.child(
            estado(
                l,
                &icons::ALERTA,
                t!("Hay demasiados archivos: los últimos no salen"),
                l.tk.warn,
            )
            .pt(4.0),
        );
    }
    let clases = c.mirada.0.clases;
    caja = caja
        .children(sin_limpiar(l, clases).map(|e| e.pt(4.0)))
        .children(a_medio_limpiar(l, clases, c.ficha.sin_lugar).map(|e| e.pt(4.0)));
    let ver = s.carpetas.ver_apartados;
    if c.mirada.0.apartados.cuantos() > 0 {
        caja = caja.child(apartados(
            l,
            &c.mirada.0.apartados,
            ver,
            None,
            |s: &mut State| {
                s.carpetas.ver_apartados = !s.carpetas.ver_apartados;
            },
        ));
    }
    titulado(l, t!("Qué sale"), caja)
}

/// «14 se quedan aquí», y al abrirlo por qué cada uno. `y_ademas` va detrás, en el mismo renglón.
pub(super) fn apartados(
    l: &Lienzo,
    que: &undaload_compartir::catalogo::Apartados,
    ver: bool,
    y_ademas: Option<String>,
    alternar: impl Fn(&mut State) + 'static,
) -> El {
    /// Ejemplos de cada clase.
    const MUESTRA: usize = 4;
    let mut aqui = tf!(
        "{} aquí",
        cuantos(que.cuantos(), t!("se queda"), t!("se quedan"))
    );
    if let Some(mas) = y_ademas {
        aqui.push_str(&format!(" · {mas}"));
    }
    let mut caja = col().w_full().child(
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(parrafo(l, aqui).grow(1.0))
            .child(
                Button::new(crate::idioma::dicho(if ver {
                    t!("Ocultar")
                } else {
                    t!("Ver cuáles")
                }))
                .variant(ButtonVariant::Ghost)
                .on_press(alternar)
                .build(&l.k)
                .label(crate::idioma::dicho(if ver {
                    t!("Ocultar los que se quedan")
                } else {
                    t!("Ver los que se quedan")
                }))
                .expanded(ver)
                .key("ver-apartados"),
            ),
    );
    if !ver {
        return caja;
    }
    for (motivo, cuantos, ejemplos) in que.por_motivo() {
        let mut dichos = ejemplos.iter().take(MUESTRA).cloned().collect::<Vec<_>>();
        if cuantos > dichos.len() {
            dichos.push(tf!("y {} más", cuantos - dichos.len()));
        }
        caja = caja.child(
            col()
                .w_full()
                .py(6.0)
                .gap(1.0)
                .child(
                    text(motivo.frase())
                        .font(l.k.ty.text_small_medium)
                        .color(l.tk.tinta[1]),
                )
                .child(dato(l, dichos.join(", ")).wrap_anywhere()),
        );
    }
    caja
}

pub(super) fn ajuste(
    l: &Lienzo,
    clave: &'static str,
    nombre: &'static str,
    explica: &'static str,
    puesto: bool,
    alternar: impl Fn(&mut State) + 'static,
) -> El {
    row()
        .w_full()
        .py(8.0)
        .gap(16.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text(nombre).font(l.k.ty.ui).color(l.tk.tinta[0]).wrap())
                .child(parrafo(l, explica)),
        )
        .child(
            Switch::new(puesto)
                .flat()
                .track_on_color(l.tk.accent_fill)
                .on_toggle(alternar)
                .build(&l.k)
                .min_h(DIANA)
                .label(crate::idioma::dicho(nombre))
                .key(clave),
        )
}

fn como_se_comparte(_: &State, l: &Lienzo, c: &Suya) -> El {
    let (id, lo_nuevo, sin_lugar) = (c.ficha.id, c.ficha.lo_nuevo, c.ficha.sin_lugar);
    let filas = [
        ajuste(l, "lo-nuevo", LO_NUEVO.0, LO_NUEVO.1, lo_nuevo, move |s| {
            carpetas::cambiar(s, id, move |c| c.lo_nuevo = !lo_nuevo);
        }),
        ajuste(
            l,
            "sin-lugar",
            SIN_LUGAR.0,
            SIN_LUGAR.1,
            sin_lugar,
            move |s| {
                carpetas::cambiar(s, id, move |c| c.sin_lugar = !sin_lugar);
            },
        ),
    ];
    bloque(l, t!("Ajustes de esta carpeta"), filas)
}

textos! { pub(super) const LO_NUEVO: (&str, &str) = (
    t!("Lo nuevo sale solo"),
    t!("Lo que añadas a la carpeta también se comparte"),
); }
textos! { pub(super) const SIN_LUGAR: (&str, &str) = (
    t!("Limpiar las fotos"),
    t!("Sin lugar, autor, número de serie ni miniatura; los vídeos, sin lugar"),
); }

/// Los documentos no se limpian: se dice antes de que salgan.
pub(super) fn sin_limpiar(l: &Lienzo, hay: Clases) -> Option<El> {
    (hay.documentos > 0).then(|| {
        let dicho = cuantos(
            hay.documentos,
            t!("documento sale como está: puede ir tu nombre dentro"),
            t!("documentos salen como están: puede ir tu nombre dentro"),
        );
        estado(l, &icons::DOCUMENTO, dicho, l.tk.tinta[1]).key("documentos")
    })
}

/// De las que salen del sensor no se puede quitar todo.
pub(super) fn a_medio_limpiar(l: &Lienzo, hay: Clases, sin_lugar: bool) -> Option<El> {
    (sin_lugar && hay.crudas > 0).then(|| {
        let dicho = cuantos(
            hay.crudas,
            t!("foto RAW puede conservar el número de serie"),
            t!("fotos RAW pueden conservar el número de serie"),
        );
        estado(l, &icons::DOCUMENTO, dicho, l.tk.tinta[1]).key("crudas")
    })
}

pub(super) fn de_otro(s: &State, l: &Lienzo, c: &DeOtro, solo: bool) -> El {
    let id = c.ficha.id;
    let (que, peso) = llegada(s, c);
    let mut dentro = col().w_full().child(
        col()
            .key("que-pasa")
            .w_full()
            .gap(2.0)
            .pb(10.0)
            .child(
                text(que)
                    .font(l.k.ty.body_medium)
                    .color(if peso == Peso::Pide {
                        l.tk.warn
                    } else {
                        l.tk.tinta[0]
                    })
                    .wrap()
                    .key("marcha-recibida"),
            )
            .children(debajo_de(c).map(|d| parrafo(l, d).key("debajo"))),
    );
    if c.total > 0
        && matches!(
            c.llegada,
            Llegada::Bajando | Llegada::EnPausaAlli | Llegada::Parada
        )
    {
        let tanto = c.bytes as f32 / c.total as f32;
        dentro = dentro
            .child(
                Progress::new(Some(tanto))
                    .height(4.0)
                    .color(l.tk.accent_fill)
                    .value_text(tf!("{:.0} %", tanto * 100.0))
                    .build(&l.k)
                    .key("avance")
                    .label(crate::idioma::dicho(tf!("Avance de {}", c.ficha.nombre))),
            )
            .child(
                parrafo(
                    l,
                    tf!(
                        "{} de {} · {} de {}",
                        formato::tamano(c.bytes),
                        formato::tamano(c.total),
                        formato::cantidad(c.enteros),
                        cuantos(c.cuantos as usize, t!("archivo"), t!("archivos"))
                    ),
                )
                .pt(6.0)
                .key("cuanto-va"),
            );
    }
    let datos = [
        respuesta(
            l,
            &icons::RED,
            t!("Por dónde va"; "el camino"),
            t!(
                "Por la red Tor, cifrado de su Mac al tuyo. Ni tú ves su dirección ni esa persona la tuya."
            ),
        ),
        respuesta(
            l,
            &icons::SALUD,
            t!("Qué se hace con lo que llega"),
            t!("Se analiza en busca de malware y sale en tu Biblioteca, como cualquier descarga."),
        ),
    ];
    dentro = col()
        .gap(ENTRE)
        .child(
            dentro
                .child(acciones(s, l, c).key("acciones"))
                .key("ahora-mismo"),
        )
        .child(bloque(l, t!("Cómo llega"), datos).key("como"));
    if let Some(hay) = &c.escaparate {
        dentro = dentro.child(contenido(s, l, &hay.0).key("que-hay"));
    }
    dentro = dentro.child(
        row()
            .key("al-final")
            .w_full()
            .gap(8.0)
            .flex_wrap()
            .children(c.ficha.destino.clone().map(|d| en_el_finder(l, d)))
            .child(
                Button::new(t!("Quitar de la lista"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| carpetas::olvidar(s, id))
                    .build(&l.k)
                    .key("olvidar-recibida")
                    .help(t!("Borra la invitación. Lo que hayas descargado se queda")),
            ),
    );
    columna(
        l,
        solo,
        &c.ficha.nombre,
        format!("recibida-abierta-{id}"),
        dentro,
    )
}

fn debajo_de(c: &DeOtro) -> Option<String> {
    Some(match &c.llegada {
        Llegada::Entrando(_) | Llegada::Mirando => {
            t!("Tor tarda un poco: de unos segundos a un par de minutos.").to_owned()
        }
        Llegada::EnPausaAlli => t!("Se vuelve a intentar sola.").to_owned(),
        Llegada::YaNoVale => {
            t!("La han retirado, ha caducado o era para una vez. Pide otra a quien te la mandó; lo que ya descargaste es tuyo.")
                .to_owned()
        }
        Llegada::Fallo(_) => {
            t!("Puede que su Mac esté dormido, sin Undaload abierta o que la haya retirado. Prueba dentro de un rato.").to_owned()
        }
        Llegada::Lista if c.escaparate.as_ref().is_some_and(|e| e.0.hola.una_vez) => {
            t!("Se puede descargar una sola vez, y es para quien empiece primero.").to_owned()
        }
        // Ya lo tiene: la fecha de una que ya no vale no dice nada.
        Llegada::Hecha(_) if c.escaparate.as_ref().is_some_and(|e| e.0.hola.una_vez) => return None,
        _ => c
            .ficha
            .caduca
            .map(|f| tf!("La invitación vale hasta el {}.", formato::dia(f.cast_signed())))?,
    })
}

fn acciones(s: &State, l: &Lienzo, c: &DeOtro) -> El {
    let id = c.ficha.id;
    let marcados = s.carpetas.marcados.len();
    let primero = |dice: String, clave: &'static str, hacer: fn(&mut State, i64)| {
        Button::new(crate::idioma::dicho(dice))
            .skin(principal(&l.k, &l.tk))
            .on_press(move |s: &mut State| hacer(s, id))
            .build(&l.k)
            .key(clave)
    };
    let mirar = || {
        Button::new(t!("Volver a mirar"))
            .on_press(move |s: &mut State| carpetas::volver_a_mirar(s, id))
            .build(&l.k)
            .key("volver-a-mirar")
    };
    let bajar = |todo: &str| {
        let dice = if marcados == 0 {
            todo.to_owned()
        } else {
            t!("Descargar lo marcado").to_owned()
        };
        primero(dice, "bajar-carpeta", carpetas::bajar)
    };
    let botones: Vec<El> = match &c.llegada {
        Llegada::Lista => vec![bajar(t!("Descargar todo"))],
        Llegada::Bajando | Llegada::EnPausaAlli => vec![
            Button::new(t!("Parar"))
                .on_press(move |s: &mut State| carpetas::parar_bajada(s, id))
                .build(&l.k)
                .key("parar-bajada"),
        ],
        Llegada::Parada => vec![primero(
            t!("Seguir"; "lo que está parado").to_owned(),
            "seguir-bajada",
            carpetas::seguir,
        )],
        Llegada::Hecha(_) if marcados > 0 => vec![bajar(""), mirar()],
        Llegada::Hecha(_) | Llegada::Quieta | Llegada::Fallo(_) => vec![mirar()],
        Llegada::Entrando(_) | Llegada::Mirando | Llegada::YaNoVale => Vec::new(),
    };
    row()
        .w_full()
        .gap(8.0)
        .py(12.0)
        .flex_wrap()
        .children(botones)
}

/// Lo que hay en la carpeta: lo de fuera del todo, con cada carpeta en una fila.
fn contenido(s: &State, l: &Lienzo, hay: &undaload_compartir::visita::Escaparate) -> El {
    /// En una ficha no se recorren miles: para eso está bajarlo todo.
    const A_LA_VISTA: usize = 200;
    let mut dentro: BTreeMap<&str, (usize, u64, bool)> = BTreeMap::new();
    for a in &hay.archivos {
        let (nombre, carpeta) = match a.ruta.find('/') {
            Some(i) => (&a.ruta[..=i], true),
            None => (a.ruta.as_str(), false),
        };
        let suyo = dentro.entry(nombre).or_insert((0, 0, carpeta));
        suyo.0 += 1;
        suyo.1 += a.tamano;
    }
    let total = dentro.len();
    let mut caja = superficie(l).py(10.0).child(
        parrafo(
            l,
            t!("Marca lo que quieras; sin marcar nada, se descarga todo."),
        )
        .pb(4.0),
    );
    for (clave, (n, bytes, carpeta)) in dentro.into_iter().take(A_LA_VISTA) {
        let suya = clave.to_owned();
        let nombre = clave.trim_end_matches('/').to_owned();
        let dice = if carpeta {
            format!(
                "{} · {}",
                cuantos(n, t!("archivo"), t!("archivos")),
                formato::tamano(bytes)
            )
        } else {
            formato::tamano(bytes)
        };
        caja = caja.child(
            row()
                .key(format!("hay-{clave}"))
                .w_full()
                .py(6.0)
                .gap(10.0)
                .items_center()
                .child(
                    casilla(s.carpetas.marcados.contains(clave), nombre.clone())
                        .hide_label()
                        .on_toggle(move |s: &mut State| carpetas::marcar(s, &suya))
                        .build(&l.k)
                        .min_h(DIANA)
                        .key(format!("marcar-{clave}")),
                )
                .child(
                    icon(
                        if carpeta {
                            &icons::CARPETA
                        } else {
                            &icons::DOCUMENTO
                        },
                        16.0,
                    )
                    .color(l.tk.tinta[2]),
                )
                .child(
                    text(nombre.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .help_when_truncated(nombre)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(dato(l, dice)),
        );
    }
    if total > A_LA_VISTA {
        caja = caja.child(dato(
            l,
            tf!("Y {} más", formato::cantidad((total - A_LA_VISTA) as u64)),
        ));
    }
    if hay.rechazados > 0 {
        caja = caja.child(
            estado(
                l,
                &icons::ALERTA,
                cuantos(
                    hay.rechazados,
                    t!("archivo no se admite: su nombre no es de fiar"),
                    t!("archivos no se admiten: su nombre no es de fiar"),
                ),
                l.tk.warn,
            )
            .pt(8.0),
        );
    }
    titulado(l, t!("Qué hay"), caja)
}
