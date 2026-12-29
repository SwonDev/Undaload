//! Lo primero de Compartir: los aparatos de casa, lo que va y viene, y el móvil.

pub(super) mod cuadros;
mod iguales;
mod por_enlace;

use crate::idioma::text;
use rune::{Align, El, Icon, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Switch};
use undaload_casa::vecindad::{Aparato, Clase, Estado, Marcha, Peticion, Sentido, Traslado};

use super::Lienzo;
use super::bloques::{DENTRO, ENTRE, bloque, superficie};
use super::paso::{self, Hace};
use super::piezas::{DIANA, dato, estado, grupo, linea, principal};
use super::trama::{Agua, tramado};
use crate::casa::fuera::ComoVa;
use crate::casa::{self, Cuadro};
use crate::formato;
use crate::icons::{self, grande};
use crate::menus::{self, Sobre};
use crate::state::{Dialogo, State};
use crate::vista::piezas::Dice as _;

/// Lo menos que mide de ancho una casilla de aparato; las de una fila se reparten lo que sobra.
const CASILLA: f32 = 136.0;
const ALTO_CASILLA: f32 = 128.0;
/// De eso, lo que es texto: su nombre en dos renglones y qué es.
const TEXTO_DE_CASILLA: f32 = 66.0;
const HUECO: f32 = 8.0;
/// Traslados acabados que se ven; los demás están en Descargas.
const ACABADOS: usize = 3;

pub(crate) fn dibujo_de(clase: Clase) -> (&'static Icon, &'static Icon) {
    match clase {
        Clase::Movil => (&icons::MOVIL, &grande::MOVIL),
        Clase::Ordenador => (&icons::PORTATIL, &grande::PORTATIL),
        Clase::Navegador => (&icons::MUNDO, &grande::RED),
        Clase::Servidor => (&icons::SERVIDOR, &grande::RED),
    }
}

/// La sección entera.
pub(super) fn seccion(s: &State, l: &Lienzo) -> El {
    col()
        .key("en-casa")
        .w_full()
        .gap(ENTRE)
        .children(s.casa.encendida().then(|| aparatos(s, l)))
        .children((!s.casa.encendida()).then(|| lo_que_llega(s, l)).flatten())
        .children(invitacion(s, l))
        .children(rezagados(s, l))
        .children(por_enlace::dados(s, l))
        // Lo que está pasando va antes: con esto en medio, el enlace que se acaba de dar no se veía.
        .children(sin_encender(s, l))
        .children(s.casa.recuerdo.movil.then(|| del_movil(s, l)))
}

/// Lo que aún no se usa, junto en un bloque y con una línea cada cosa: qué es, y con qué se enciende.
fn sin_encender(s: &State, l: &Lienzo) -> Option<El> {
    let mut filas = Vec::new();
    if !s.casa.encendida() {
        filas.push(por_encender(
            l,
            t!("En casa"),
            t!("Por la wifi, con Undaload en otro Mac o con LocalSend en cualquier aparato"),
            Some(mando_de_casa(s, l)),
        ));
    }
    if !s.casa.recuerdo.movil {
        filas.push(por_encender(
            l,
            t!("Desde el móvil"),
            t!("Una página, solo en casa, para manejar Undaload y ver tu Biblioteca"),
            Some(mando_del_movil(s, l)),
        ));
    }
    if super::carpetas::vacia(s) {
        filas.push(por_encender(
            l,
            t!("Con quien está lejos"),
            t!(
                "Una carpeta, cifrada y por Tor, solo para quien invites y tenga Undaload en su Mac. Aún es \
                 experimental"
            ),
            None,
        ));
    }
    (!filas.is_empty()).then(|| bloque_suelto(l, filas.into_iter()).key("sin-encender"))
}

fn por_encender(l: &Lienzo, que: &'static str, para_que: &'static str, mando: Option<El>) -> El {
    row()
        .w_full()
        .px(DENTRO - 4.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(que).font(l.k.ty.ui).color(l.tk.tinta[0]))
                .child(dato(l, para_que).max_lines(0)),
        )
        .children(mando)
}

fn mando_de_casa(s: &State, l: &Lienzo) -> El {
    interruptor(
        l,
        "encender-casa",
        t!("Mandar y recibir en casa"),
        s.casa.encendida(),
        casa::encender,
    )
}

fn mando_del_movil(s: &State, l: &Lienzo) -> El {
    interruptor(
        l,
        "encender-movil",
        t!("Entrar desde el móvil"),
        s.casa.recuerdo.movil,
        casa::encender_movil,
    )
}

/// Lo que ocupa de alto, para saber cuánta agua cabe debajo.
pub(super) fn alto(s: &State, l: &Lienzo) -> f32 {
    let c = &s.casa;
    // Lo que no se usa va en un bloque, a una fila cada cosa; en estrecho, su línea se parte.
    let sin_usar = [!c.encendida(), !c.recuerdo.movil, super::carpetas::vacia(s)];
    let sin_usar = sin_usar.into_iter().filter(|si| *si).count() as f32;
    let mut alto = sin_usar * l.k.text_size(if l.compacto { 82.0 } else { 62.0 });
    if c.recuerdo.movil {
        alto += 230.0;
    }
    if c.encendida() {
        alto += 70.0;
        alto += if c.gente.aparatos.is_empty() {
            160.0
        } else {
            60.0
        };
        let filas = c.gente.aparatos.len().div_ceil(por_fila(s, l).0);
        alto += if l.compacto {
            64.0 * c.gente.aparatos.len() as f32
        } else {
            (alto_de_casilla(l) + HUECO) * filas as f32
        };
        let iguales = c.iguales.carpetas.len() + c.iguales.propuestas.len();
        if iguales > 0 {
            alto += 56.0 + l.k.text_size(if l.compacto { 96.0 } else { 62.0 }) * iguales as f32;
        }
        alto += 104.0
            * c.gente
                .traslados
                .iter()
                .filter(|t| casa::en_marcha(t))
                .count() as f32;
    }
    let enlaces = c.enlaces.dados.len();
    if enlaces > 0 {
        alto += 56.0 + l.k.text_size(if l.compacto { 104.0 } else { 62.0 }) * enlaces as f32;
    }
    let filas = usize::from(c.web.invitacion.is_some()) + usize::from(c.web.rezagados > 0);
    alto += 90.0 * filas as f32;
    alto + 48.0 * c.web.moviles.len() as f32
}

fn interruptor(
    l: &Lienzo,
    clave: &'static str,
    nombre: &'static str,
    puesto: bool,
    cambiar: fn(&mut State, bool),
) -> El {
    Switch::new(puesto)
        .flat()
        .track_on_color(l.tk.accent_fill)
        .on_toggle(move |s: &mut State| cambiar(s, !puesto))
        .build(&l.k)
        .min_h(DIANA)
        .label(crate::idioma::dicho(nombre))
        .key(clave)
}

/// Un título con su interruptor y, debajo, lo que hay que saber.
fn cabeza(l: &Lienzo, titulo: &'static str, debajo: El, mando: El) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(grupo(l, titulo))
                .child(debajo),
        )
        .child(mando)
}

fn parrafo(l: &Lienzo, dicho: impl Into<String>) -> El {
    text(dicho.into())
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[1])
        .wrap()
        .max_w(520.0)
}

fn suave(
    l: &Lienzo,
    clave: &'static str,
    nombre: &str,
    hacer: impl Fn(&mut State) + 'static,
) -> El {
    Button::new(crate::idioma::dicho(nombre.to_owned()))
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut State| hacer(s))
        .build(&l.k)
        .key(clave)
}

/// Con lo de casa apagado: quien tiene un enlace puede mandar algo aunque lo esté.
fn lo_que_llega(s: &State, l: &Lienzo) -> Option<El> {
    let gente = &s.casa.gente;
    let piden = gente.peticiones.iter().enumerate();
    let vivos = gente.traslados.iter().filter(|t| casa::en_marcha(t));
    let filas: Vec<El> = piden
        .map(|(i, p)| peticion(l, p, i == 0))
        .chain(vivos.map(|t| traslado(s, l, t)))
        .collect();
    (!filas.is_empty()).then(|| col().w_full().gap(12.0).children(filas))
}

fn aparatos(s: &State, l: &Lienzo) -> El {
    let c = &s.casa;
    let mando = mando_de_casa(s, l);
    let mut pieza =
        col()
            .w_full()
            .gap(12.0)
            .child(cabeza(l, t!("En casa"), quien_soy(s, l), mando));
    if let Some(mal) = que_falla(s, l) {
        return pieza.child(mal);
    }
    let primera = c.gente.peticiones.first().map(|p| p.id);
    let suyas = c.gente.peticiones.iter();
    pieza = pieza.children(suyas.map(|p| peticion(l, p, primera == Some(p.id))));
    let (vivos, acabados): (Vec<&Traslado>, Vec<&Traslado>) =
        c.gente.traslados.iter().partition(|t| casa::en_marcha(t));
    pieza = pieza.children(vivos.into_iter().map(|t| traslado(s, l, t)));
    pieza = pieza.child(if c.gente.aparatos.is_empty() {
        nadie(s, l)
    } else {
        col().w_full().gap(8.0).child(los_que_hay(s, l)).child(
            dato(
                l,
                t!("Pulsa uno, o suéltale algo encima. En el móvil hace falta LocalSend."),
            )
            .key("como-se-manda")
            .max_lines(0),
        )
    });
    pieza = pieza.children(iguales::bloque(s, l));
    if !acabados.is_empty() {
        let filas = acabados
            .into_iter()
            .take(ACABADOS)
            .map(|t| acabado(s, l, t));
        pieza = pieza.child(bloque(l, t!("Lo último"), filas));
    }
    pieza.child(
        row()
            .w_full()
            .ml(-10.0)
            .gap(4.0)
            .flex_wrap()
            .child(suave(
                l,
                "para-quien-no-tiene-nada",
                t!("Recibir de un navegador"),
                |s| casa::invitar(s, Vec::new()),
            ))
            .child(suave(
                l,
                "llamar-a-una-direccion",
                t!("No sale el que busco"),
                |s| {
                    s.abrir(Dialogo::Casa(Cuadro::Direccion {
                        texto: rune::TextEdit::new(""),
                        fallo: None,
                        llamando: false,
                    }));
                },
            )),
    )
}

/// Cómo lo ven los demás, y cambiarlo.
fn quien_soy(s: &State, l: &Lienzo) -> El {
    let nombre = if s.casa.recuerdo.nombre.is_empty() {
        casa::montaje::que_mac_es()
    } else {
        s.casa.recuerdo.nombre.clone()
    };
    row()
        .gap(4.0)
        .items_center()
        .min_w(0.0)
        .child(dato(l, tf!("Te ven como «{nombre}»")).truncate())
        .child(
            IconButton::new(&icons::RENOMBRAR)
                .variant(IconButtonVariant::GhostMuted)
                .dice(t!("Cambiar el nombre con el que te ven"))
                .on_press(|s: &mut State| {
                    let antes = rune::TextEdit::new(&s.casa.recuerdo.nombre);
                    s.abrir(Dialogo::Casa(Cuadro::Nombre(antes)));
                })
                .build(&l.k)
                .key("nombre-en-casa-cambiar"),
        )
}

/// Lo que impide que funcione, con lo que hay que hacer.
pub(super) fn que_falla(s: &State, l: &Lienzo) -> Option<El> {
    let dicho = match &s.casa.gente.estado {
        Estado::SinRed => {
            t!("Este Mac no está en ninguna red de casa. Enciende el Wi-Fi o conecta el cable, y seguirá solo.")
                .to_owned()
        }
        Estado::Fallo(motivo) => formato::mayuscula(motivo),
        Estado::Encendida(_) | Estado::Apagada => return None,
    };
    Some(
        superficie(l)
            .py(DENTRO)
            .role("status")
            .child(estado(l, &icons::ALERTA, dicho, l.tk.warn)),
    )
}

fn nadie(s: &State, l: &Lienzo) -> El {
    let busca = s.casa.gente.buscando || s.casa.encendiendo;
    let (titulo, debajo) = if busca {
        (
            t!("Buscando aparatos"),
            t!("Los que tengan la app abierta van saliendo aquí."),
        )
    } else {
        (
            t!("No hay nadie más ahora"),
            t!("Abre Undaload o LocalSend en el otro aparato, en esta misma red, y saldrá solo."),
        )
    };
    superficie(l)
        .key("nadie-en-casa")
        .py(20.0)
        .gap(6.0)
        .items_center()
        .role("status")
        .child(el().w_full().max_w(280.0).h(36.0).child(paso::ola(
            s,
            l,
            36.0,
            if busca { Hace::Busca } else { Hace::Nada },
        )))
        .child(text(titulo).font(l.k.ty.ui_medium).color(l.tk.tinta[0]))
        .child(
            text(debajo)
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .align(Align::Center)
                .wrap()
                .max_w(360.0),
        )
}

fn los_que_hay(s: &State, l: &Lienzo) -> El {
    let todos = s.casa.gente.aparatos.iter();
    if l.compacto {
        return bloque_suelto(l, todos.map(|a| renglon(s, l, a)));
    }
    row()
        .key("aparatos")
        .role("group")
        .label(t!("Aparatos de casa"))
        .w_full()
        .gap(HUECO)
        .flex_wrap()
        .children(todos.map(|a| casilla(s, l, a, por_fila(s, l).1)))
}

fn bloque_suelto(l: &Lienzo, filas: impl Iterator<Item = El>) -> El {
    let mut dentro = superficie(l).px(4.0);
    for (i, fila) in filas.enumerate() {
        if i > 0 {
            dentro = dentro.child(linea(l));
        }
        dentro = dentro.child(fila);
    }
    dentro
}

/// Qué se dice de un aparato debajo de su nombre.
pub(crate) fn que_es(s: &State, a: &Aparato) -> String {
    if !a.presente {
        return t!("No está ahora").to_owned();
    }
    if !a.cifrado {
        return t!("Sin cifrar: no se usa").to_owned();
    }
    match (a.de_confianza, a.undaload) {
        (true, _) if casa::es_mio(s, &a.huella) == Some(true) => t!("También es tuyo").to_owned(),
        (true, _) => t!("De confianza").to_owned(),
        (false, true) => t!("Undaload").to_owned(),
        _ if a.modelo.is_empty() => "LocalSend".to_owned(),
        _ => tf!("LocalSend · {}", a.modelo),
    }
}

fn agua_de(s: &State, l: &Lienzo, a: &Aparato) -> (f32, Agua) {
    match s.casa.con(&a.huella) {
        Some(t) if t.total > 0 => (t.bytes as f32 / t.total as f32, Agua::Marea),
        _ if !a.presente || !a.cifrado => (0.5, Agua::De(l.tk.tinta[3])),
        _ => (0.5, Agua::Marea),
    }
}

fn con_lo_suyo(pieza: El, a: &Aparato) -> El {
    let (huella, vale) = (a.huella, a.presente && a.cifrado);
    if !vale {
        return pieza.disabled(true);
    }
    pieza
        .on_press(move |_: &mut State, tx: &mut Tx| casa::elegir_para(tx, huella))
        // Entre dos Undaload es un gesto: soltarlo encima.
        .on_drop_files(
            move |s: &mut State, rutas: &[std::path::PathBuf], _: &mut Tx| {
                s.arrastrando = false;
                casa::enviar(s, huella, rutas.to_vec(), None);
            },
        )
}

/// Cuántas casillas caben en una fila y lo que mide cada una.
fn por_fila(s: &State, l: &Lienzo) -> (usize, f32) {
    let mut ancho = l.panel;
    if s.carpetas.abierta.is_some() && l.ancho >= super::resultados::DOS_COLUMNAS {
        ancho -= super::piezas::ancho_panel(s, l);
    }
    let ancho = (ancho - 2.0 * super::piezas::margen(l)).min(super::piezas::ANCHO_AJUSTES);
    let caben = (((ancho + HUECO) / (CASILLA + HUECO)) as usize).max(1);
    let hay = s.casa.gente.aparatos.len();
    let caben = match hay {
        // Pocas se reparten la fila.
        1..=4 => caben.min(hay.max(2)),
        // Ni una sola debajo de las demás.
        _ if caben > 2 && hay % caben == 1 => caben - 1,
        _ => caben,
    };
    let mide = (ancho - HUECO * (caben - 1) as f32) / caben as f32;
    (caben, mide.floor())
}

/// La de su palabra de confianza: en ámbar, la que avisa de que no cifra.
fn tinta_de_que_es(l: &Lienzo, a: &Aparato) -> rune::Color {
    if a.presente && !a.cifrado {
        l.tk.warn
    } else {
        l.tk.tinta[2]
    }
}

/// Crece lo que crece la letra, y no el dibujo.
fn alto_de_casilla(l: &Lienzo) -> f32 {
    ALTO_CASILLA - TEXTO_DE_CASILLA + l.k.text_size(TEXTO_DE_CASILLA)
}

fn casilla(s: &State, l: &Lienzo, a: &Aparato, ancho: f32) -> El {
    let clave = a.huella.to_string();
    let (_, dibujo) = dibujo_de(a.clase);
    let tinta = l.tk.tinta[if a.presente && a.cifrado { 0 } else { 2 }];
    let debajo = que_es(s, a);
    let dentro = col()
        .key(format!("aparato-{clave}"))
        .on_secondary_press(menus::al_pulsar(Sobre::Aparato(clave.clone())))
        .size(ancho, alto_de_casilla(l))
        .px(12.0)
        .py(12.0)
        .gap(3.0)
        .justify_end()
        .radius(l.tk.r_card)
        .fill(l.tk.fill[0])
        .border(1.0, l.tk.line[0])
        .hover_fill(l.tk.fill[1])
        .role("button")
        .label(crate::idioma::dicho(tf!(
            "Mandar algo a {}. {debajo}",
            a.nombre
        )))
        .child(el().grow(1.0).min_h(0.0).child(tramado(
            s,
            l,
            dibujo,
            48.0,
            tinta,
            agua_de(s, l, a),
            &clave,
        )))
        .child(
            text(a.nombre.clone())
                .font(l.k.ty.ui_medium)
                .color(tinta)
                .wrap()
                .max_lines(2)
                .help_when_truncated(a.nombre.clone()),
        )
        .child(dato(l, debajo).color(tinta_de_que_es(l, a)).truncate());
    el().size(ancho, alto_de_casilla(l))
        .child(con_lo_suyo(dentro, a))
        .children(mas(l, a).map(|m| m.absolute(ancho - 36.0, 8.0)))
}

fn renglon(s: &State, l: &Lienzo, a: &Aparato) -> El {
    let clave = a.huella.to_string();
    let (_, dibujo) = dibujo_de(a.clase);
    let tinta = l.tk.tinta[if a.presente && a.cifrado { 0 } else { 2 }];
    let debajo = que_es(s, a);
    let zona = row()
        .key(format!("aparato-{clave}"))
        .on_secondary_press(menus::al_pulsar(Sobre::Aparato(clave.clone())))
        .grow(1.0)
        .min_w(0.0)
        .py(10.0)
        .px(8.0)
        .gap(12.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[1])
        .role("button")
        .label(crate::idioma::dicho(tf!(
            "Mandar algo a {}. {debajo}",
            a.nombre
        )))
        .child(tramado(s, l, dibujo, 36.0, tinta, agua_de(s, l, a), &clave))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(a.nombre.clone())
                        .font(l.k.ty.ui_medium)
                        .color(tinta)
                        .truncate(),
                )
                .child(dato(l, debajo).color(tinta_de_que_es(l, a)).truncate()),
        );
    row()
        .w_full()
        .items_center()
        .child(con_lo_suyo(zona, a))
        .children(mas(l, a))
}

/// Lo que se puede hacer con él además de mandarle algo.
fn mas(l: &Lienzo, a: &Aparato) -> Option<El> {
    let empareja = a.presente && a.undaload && !a.de_confianza;
    if !empareja && !a.de_confianza {
        return None;
    }
    let clave = format!("mas-aparato-{}", a.huella);
    let (suyo, ancla) = (Sobre::Aparato(a.huella.to_string()), clave.clone());
    Some(
        IconButton::new(&icons::MAS_OPCIONES)
            .variant(IconButtonVariant::GhostMuted)
            .dice_corto(t!("Más opciones"), tf!("Más opciones de {}", a.nombre))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                menus::abrir(s, suyo.clone(), ancla.clone(), tx);
            })
            .build(&l.k)
            .key(clave),
    )
}

/// Alguien espera un sí. A quien va primero se le contesta antes que nada.
fn peticion(l: &Lienzo, p: &Peticion, primera: bool) -> El {
    let boton = Button::new(t!("Verlo"));
    let boton = if primera {
        boton.skin(principal(&l.k, &l.tk))
    } else {
        boton
    };
    let id = p.id;
    let (dibujo, _) = dibujo_de(p.de.clase);
    superficie(l)
        .key(format!("piden-{id}"))
        .role("status")
        .py(12.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .flex_wrap()
                .child(icon(dibujo, 20.0).color(l.tk.tinta[1]))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(160.0)
                        .gap(2.0)
                        .child(
                            text(tf!("{} te manda algo", p.de.nombre))
                                .font(l.k.ty.ui_medium)
                                .color(l.tk.tinta[0])
                                .truncate(),
                        )
                        .child(dato(l, casa::que_piden(p)).truncate()),
                )
                .child(
                    boton
                        .on_press(move |s: &mut State| {
                            s.abrir(Dialogo::Casa(Cuadro::Piden(id)));
                        })
                        .build(&l.k)
                        .key(format!("ver-peticion-{id}")),
                ),
        )
}

/// El enlace para navegadores que sigue valiendo: se vuelve a enseñar o se retira.
fn invitacion(s: &State, l: &Lienzo) -> Option<El> {
    let e = s.casa.web.invitacion.as_ref()?;
    let titulo = match &s.casa.lleva {
        Some(que) => tf!("«{que}», para quien abra tu enlace"),
        None => t!("Recibes de quien abra tu enlace").to_owned(),
    };
    let quedan = e.hasta.saturating_duration_since(std::time::Instant::now());
    let minutos = quedan.as_secs().div_ceil(60).max(1);
    let mut debajo = if minutos == 1 {
        t!("Vale un minuto más").to_owned()
    } else {
        tf!("Vale {minutos} minutos más")
    };
    match (casa::se_lo_llevan(&s.casa.web), s.casa.web.invitados) {
        (Some(dicho), _) => {
            debajo.push_str(" · ");
            debajo.push_str(&formato::minuscula(&dicho));
        }
        (None, 0) => {}
        (None, 1) => debajo.push_str(t!(" · ha entrado un aparato")),
        (None, n) => debajo.push_str(&tf!(" · han entrado {n} aparatos")),
    }
    let dichos = col()
        .grow(1.0)
        .min_w(160.0)
        .gap(2.0)
        .child(
            text(titulo.clone())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .truncate()
                .help_when_truncated(titulo),
        )
        .child(dato(l, debajo).max_lines(0));
    let mandos = row()
        .gap(4.0)
        .child(suave(
            l,
            "retirar-invitacion",
            t!("Retirar"),
            casa::retirar_invitacion,
        ))
        .child(
            Button::new(t!("Ver el código"))
                .on_press(casa::ensenar_invitacion)
                .build(&l.k)
                .key("ver-invitacion"),
        );
    Some(
        superficie(l).key("invitacion-viva").py(12.0).child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .flex_wrap()
                .child(icon(&icons::MUNDO, 20.0).color(l.tk.tinta[1]))
                .child(dichos)
                .child(mandos),
        ),
    )
}

/// Quien sigue bajando algo con un enlace que ya ha caducado: termina solo, o se corta.
fn rezagados(s: &State, l: &Lienzo) -> Option<El> {
    let titulo = match s.casa.web.rezagados {
        0 => return None,
        1 => t!("Un aparato aún puede terminar de descargar").to_owned(),
        n => tf!("{n} aparatos aún pueden terminar de descargar"),
    };
    let dichos = col()
        .grow(1.0)
        .min_w(160.0)
        .gap(2.0)
        .child(text(titulo).font(l.k.ty.ui_medium).color(l.tk.tinta[0]))
        .child(
            dato(
                l,
                t!("Tu enlace ha caducado: solo vale para lo que ya se estaba descargando"),
            )
            .max_lines(0),
        );
    Some(
        superficie(l).key("rezagados").py(12.0).child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .flex_wrap()
                .child(icon(&icons::MUNDO, 20.0).color(l.tk.tinta[1]))
                .child(dichos)
                .child(suave(
                    l,
                    "cortar-rezagados",
                    t!("Parar"),
                    casa::cortar_rezagados,
                )),
        ),
    )
}

/// Lo que está pasando: la ola va de un aparato al otro.
fn traslado(s: &State, l: &Lienzo, t: &Traslado) -> El {
    let id = t.id;
    let viene = t.sentido == Sentido::Entra;
    let pasado = if t.total == 0 {
        0.0
    } else {
        t.bytes as f32 / t.total as f32
    };
    let (_, suyo) = dibujo_de(t.con.clase);
    let hace = match (&t.marcha, viene) {
        (Marcha::Esperando, _) => Hace::Busca,
        (_, true) => Hace::Viene(pasado),
        _ => Hace::Va(pasado),
    };
    let lado = if l.compacto { 32.0 } else { 40.0 };
    let clave = format!("traslado-{id}");
    let nivel_aqui = if viene { pasado } else { 1.0 - pasado };
    let punta = |dibujo, nivel: f32, de: &str| {
        tramado(s, l, dibujo, lado, l.tk.tinta[0], (nivel, Agua::Marea), de).key(de.to_owned())
    };
    let titulo = if viene {
        tf!("«{}», de {}", crate::obra::titulo(&t.titulo), t.con.nombre)
    } else {
        tf!("«{}», a {}", crate::obra::titulo(&t.titulo), t.con.nombre)
    };
    let mut cuenta = Vec::new();
    if t.archivos > 1 {
        cuenta.push(casa::cuantos_de(t));
    }
    if t.total > 0 {
        cuenta.push(formato::tamano(t.total));
    }
    cuenta.push(casa::como_va(t));
    let tanto = (pasado * 100.0).round();
    superficie(l)
        .key(clave.clone())
        .py(12.0)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .items_center()
                .role("progressbar")
                .label(crate::idioma::dicho(tf!("{titulo}, {tanto} %")))
                .child(punta(
                    &grande::PORTATIL,
                    nivel_aqui,
                    &format!("{clave}-aqui"),
                ))
                .child(paso::ola(s, l, lado, hace))
                .child(punta(
                    suyo,
                    if viene { 1.0 - pasado } else { pasado },
                    &format!("{clave}-alli"),
                )),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(titulo.clone())
                                .font(l.k.ty.ui_medium)
                                .color(l.tk.tinta[0])
                                .truncate()
                                .help_when_truncated(titulo),
                        )
                        .child(dato(l, cuenta.join(" · ")).wrap().max_lines(2)),
                )
                .child(
                    Button::new(t!("Parar"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State| casa::parar(s, id))
                        .build(&l.k)
                        .key(format!("parar-traslado-{id}")),
                ),
        )
}

/// Uno que ya ha acabado, bien o mal.
fn acabado(s: &State, l: &Lienzo, t: &Traslado) -> El {
    let id = t.id;
    let bien = t.marcha == Marcha::Hecho;
    let dicho = casa::como_va(t);
    let ruta = t.ruta.clone();
    let repite = !bien && casa::se_repite(s, id);
    row()
        .key(format!("acabado-{id}"))
        .w_full()
        .py(l.aire(8.0))
        .gap(10.0)
        .items_center()
        .child(
            icon(if bien { &icons::HECHO } else { &icons::ALERTA }, 16.0).color(if bien {
                l.tk.ok
            } else {
                l.tk.warn
            }),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(crate::obra::titulo(&t.titulo))
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(
                    text(dicho)
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[if bien { 2 } else { 1 }])
                        .wrap()
                        .max_lines(2),
                ),
        )
        .children(ruta.map(|_| {
            suave(l, "ver-en-descargas", t!("Ver en Descargas"), |s| {
                s.ir_a(crate::state::Pantalla::Descargas);
            })
            .key(format!("ver-llegado-{id}"))
        }))
        .children(repite.then(|| {
            Button::new(t!("Volver a mandarlo"))
                .on_press(move |s: &mut State| casa::repetir(s, id))
                .build(&l.k)
                .key(format!("repetir-traslado-{id}"))
        }))
        .child(
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::GhostMuted)
                .dice(tf!(
                    "Quitar «{}» de esta lista",
                    crate::obra::titulo(&t.titulo)
                ))
                .on_press(move |s: &mut State| casa::quitar(s, id))
                .build(&l.k)
                .key(format!("quitar-traslado-{id}")),
        )
}

fn del_movil(s: &State, l: &Lienzo) -> El {
    let c = &s.casa;
    let debajo = parrafo(
        l,
        t!(
            "Desde el navegador del móvil, en casa: ver las descargas, pausar, añadir, buscar y ver lo de tu Biblioteca."
        ),
    );
    let mut pieza = col().w_full().gap(12.0).child(cabeza(
        l,
        t!("Desde el móvil"),
        debajo,
        mando_del_movil(s, l),
    ));
    if let Some(fallo) = &c.web.fallo {
        let dicho = formato::mayuscula(fallo);
        return pieza.child(estado(l, &icons::ALERTA, dicho, l.tk.warn));
    }
    if !c.web.moviles.is_empty() {
        let filas = c.web.moviles.iter().map(|m| {
            let (id, dentro) = (m.id.clone(), c.web.dentro.contains(&m.id));
            let cuando = if dentro {
                t!("Dentro ahora").to_owned()
            } else {
                tf!("Entró por última vez el {}", formato::dia(m.ultima))
            };
            let cuando = if m.lejos {
                tf!("{cuando} · Desde fuera de casa")
            } else {
                cuando
            };
            row()
                .key(format!("movil-{id}"))
                .w_full()
                .py(l.aire(8.0))
                .gap(10.0)
                .items_center()
                .child(icon(&icons::MOVIL, 18.0).color(l.tk.tinta[1]))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(m.nombre.clone())
                                .font(l.k.ty.ui)
                                .color(l.tk.tinta[0])
                                .truncate(),
                        )
                        .child(dato(l, cuando).color(if dentro { l.tk.ok } else { l.tk.tinta[2] })),
                )
                .child(
                    Button::new(t!("Quitar"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State| casa::quitar_movil(s, &id))
                        .build(&l.k)
                        .label(crate::idioma::dicho(tf!(
                            "Quitar {}: dejará de poder entrar",
                            m.nombre
                        )))
                        .key(format!("quitar-movil-{}", m.id)),
                )
        });
        pieza = pieza.child(bloque(l, t!("Pueden entrar"), filas));
    }
    pieza
        .child(
            row().w_full().child(
                Button::new(crate::idioma::dicho(if c.web.moviles.is_empty() {
                    t!("Emparejar un móvil")
                } else {
                    t!("Emparejar otro móvil")
                }))
                .on_press(casa::emparejar_movil)
                .build(&l.k)
                .key("emparejar-movil"),
            ),
        )
        .child(desde_fuera(s, l))
}

/// La misma página, por Tor. Se dice qué hace falta en el móvil y que va más despacio, antes de encenderla.
fn desde_fuera(s: &State, l: &Lienzo) -> El {
    let puesta = s.casa.recuerdo.desde_fuera;
    let debajo = parrafo(
        l,
        t!(
            "La misma página, por Tor y sin abrir ningún puerto. En el móvil hace falta un navegador de Tor: Tor Browser en \
             Android, Onion Browser en iPhone. Va más despacio que en casa, y el Mac tiene que estar encendido."
        ),
    );
    let mando = interruptor(
        l,
        "encender-desde-fuera",
        t!("Entrar también desde fuera de casa"),
        puesta,
        casa::fuera::encender,
    );
    let como = puesta.then(|| match &s.casa.fuera.como {
        ComoVa::Apagada => estado(l, &icons::RED, t!("Preparándolo"), l.tk.tinta[1]),
        ComoVa::Entrando(tanto) => estado(
            l,
            &icons::RED,
            tf!("Entrando en Tor, {tanto} %"),
            l.tk.tinta[1],
        ),
        ComoVa::Publicando => estado(
            l,
            &icons::RED,
            t!("Preparando la dirección: tarda un minuto o dos"),
            l.tk.tinta[1],
        ),
        ComoVa::Lista => estado(
            l,
            &icons::HECHO,
            t!("Ya se puede entrar desde fuera"),
            l.tk.ok,
        ),
        ComoVa::Fallo(motivo) => estado(
            l,
            &icons::ALERTA,
            tf!("Ahora no se puede: {motivo}. Se sigue intentando"),
            l.tk.warn,
        ),
    });
    let emparejar = (puesta && s.casa.fuera.como == ComoVa::Lista).then(|| {
        row().w_full().child(
            Button::new(t!("Emparejar desde fuera"))
                .on_press(casa::fuera::emparejar)
                .build(&l.k)
                .key("emparejar-desde-fuera"),
        )
    });
    col()
        .key("desde-fuera")
        .w_full()
        .gap(12.0)
        .child(cabeza(l, t!("También fuera de casa"), debajo, mando))
        .children(como.map(|c| c.key("como-va-fuera").live_region(rune::LiveRegion::Polite)))
        .children(emparejar)
}
