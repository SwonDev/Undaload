//! Compartir: las carpetas que da la persona y las que le dan. De cada una se dicen tres cosas, siempre las
//! mismas y en el mismo orden: con quién, por dónde va y qué se ve desde fuera.

pub(super) mod cuadros;
pub(crate) mod ficha;

use crate::idioma::text;
use rune::{El, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Progress};
use undaload_engines::store::carpetas::Con;

use super::piezas::{
    ANCHO_AJUSTES, ancho_panel, cabecera_en, con_ficha, cuerpo, dato, grupo, linea, principal,
};
use super::{Lienzo, marea::Mar, resultados::DOS_COLUMNAS};
use crate::carpetas::taller::{DeOtro, Llegada, Marcha, Suya};
use crate::carpetas::{self, Abierta};
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::state::{State, Verificacion};
use crate::vista::piezas::Dice as _;

/// No hay nada que enseñar todavía.
pub(super) fn vacia(s: &State) -> bool {
    s.carpetas.vacia()
}

/// El agua que cabe al pie cuando las carpetas son pocas, como en los resultados. Con la ficha al lado, ninguna.
pub(super) fn mar(s: &State, l: &Lienzo) -> Mar {
    /// La cabecera de la sección, el resumen y el aire de debajo de la última.
    const LO_DEMAS: f32 = 56.0 + 64.0 + 34.0;
    let c = &s.carpetas;
    if c.abierta.is_some() {
        return Mar::Bajamar;
    }
    let filas = (c.foto.suyas.len() + c.foto.recibidas.len()) as f32 * l.k.text_size(96.0);
    let otras = if c.foto.recibidas.is_empty() {
        0.0
    } else {
        l.k.text_size(60.0)
    };
    // En estrecho los botones ocupan dos renglones.
    let botones = if l.compacto { 100.0 } else { 46.0 };
    let casa = super::casa::alto(s, l);
    let libre = l.alto - l.flota - LO_DEMAS - l.cristal - filas - otras - botones - casa;
    [Mar::Orilla, Mar::Remanso]
        .into_iter()
        .find(|mar| libre >= mar.nivel())
        .unwrap_or(Mar::Bajamar)
}

pub fn pantalla(s: &State, l: &Lienzo) -> El {
    let solo = l.ancho < DOS_COLUMNAS;
    let ficha = s.carpetas.abierta.and_then(|cual| match cual {
        Abierta::Suya(id) => Some(ficha::suya(s, l, s.carpetas.suya(id)?, solo)),
        Abierta::DeOtro(id) => Some(ficha::de_otro(s, l, s.carpetas.de_otro(id)?, solo)),
    });
    match ficha {
        Some(ficha) if solo => ficha,
        ficha => {
            s.recogida.que_corra();
            con_ficha(s, l, ancho_panel(s, l), lista(s, l), ficha)
        }
    }
}

fn abrir_una(l: &Lienzo) -> El {
    Button::new(t!("Abrir una invitación"))
        .on_press(|s: &mut State| carpetas::abrir_invitacion(s, ""))
        .build(&l.k)
        .key("abrir-invitacion")
}

fn compartir_una(s: &State, l: &Lienzo) -> El {
    let boton = Button::new(t!("Compartir una carpeta"));
    // Con la de otro abierta, lo principal es bajarla; y si alguien de casa u otro Mac suyo espera un sí, contestarle.
    let esperan = !s.casa.gente.peticiones.is_empty() || !s.casa.iguales.propuestas.is_empty();
    let boton = if esperan || matches!(s.carpetas.abierta, Some(Abierta::DeOtro(_))) {
        boton
    } else {
        boton.skin(principal(&l.k, &l.tk))
    };
    boton
        .on_press(|_: &mut State, tx: &mut Tx| carpetas::elegir(tx))
        .build(&l.k)
        .key("compartir-carpeta")
}

/// Un archivo suelto se manda a una persona; en su cuadro se puede cambiar a cualquiera, por torrent o eD2k.
fn compartir_un_archivo(l: &Lienzo) -> El {
    Button::new(t!("Un archivo suelto"))
        .on_press(|_: &mut State, tx: &mut Tx| crate::runtime::elegir_archivo_para_compartir(tx))
        .build(&l.k)
        .label(t!("Compartir un archivo suelto"))
        .help(t!("Con una persona, o con cualquiera que tenga el enlace"))
        .key("compartir-archivo")
}

/// Los tres, siempre en el mismo orden y lo primero: a eso se viene. Junto al título no caben con una ficha al lado, y
/// abrir una no puede cambiarlos de sitio.
fn botones(s: &State, l: &Lienzo) -> El {
    row()
        .key("botones-compartir")
        .gap(8.0)
        .flex_wrap()
        .child(compartir_una(s, l))
        .child(compartir_un_archivo(l))
        .child(abrir_una(l))
}

fn lista(s: &State, l: &Lienzo) -> El {
    let (barra_ext, barra) = cabecera_en(l, t!("Compartir"), ANCHO_AJUSTES);
    col()
        .w_full()
        .h_full()
        // El título, encima de lo suyo: la lista va a la izquierda.
        .child(barra_ext.justify_start().child(barra))
        .child(llena(s, l))
}

fn llena(s: &State, l: &Lienzo) -> El {
    let c = &s.carpetas;
    let mut lista = col()
        .w_full()
        .max_w(ANCHO_AJUSTES)
        .child(botones(s, l).w_full().pb(24.0))
        .child(super::casa::seccion(s, l).pb(32.0));
    if !c.foto.suyas.is_empty() {
        lista = lista.child(resumen(s, l));
        for (i, suya) in c.foto.suyas.iter().enumerate() {
            if i > 0 {
                lista = lista.child(linea(l));
            }
            lista = lista.child(fila_suya(s, l, suya));
        }
    }
    if !c.foto.recibidas.is_empty() {
        let aire = if c.foto.suyas.is_empty() { 0.0 } else { 32.0 };
        lista = lista.child(grupo(l, t!("Comparten contigo")).pt(aire).pb(4.0));
        for (i, otra) in c.foto.recibidas.iter().enumerate() {
            if i > 0 {
                lista = lista.child(linea(l));
            }
            lista = lista.child(fila_de_otro(s, l, otra));
        }
    }
    // A la izquierda, como en Descargas: al abrir una ficha, la fila pulsada no se va de debajo del puntero.
    cuerpo(l, "lista-carpetas").items_start().child(lista)
}

/// En Ajustes: cuántas hay y cómo añadir otra.
pub(super) fn en_ajustes(s: &State, l: &Lienzo) -> super::ajustes::Ajuste {
    let n = s.carpetas.foto.suyas.len();
    let nota = if n == 0 {
        t!("Ninguna. En privado, solo entra quien tú invites, y por Tor").to_owned()
    } else {
        let nombres: Vec<&str> = s
            .carpetas
            .foto
            .suyas
            .iter()
            .take(3)
            .map(|c| c.ficha.nombre.as_str())
            .collect();
        let mut dicho = nombres.join(", ");
        if n > 3 {
            dicho.push_str(&tf!(" y {} más", n - 3));
        }
        dicho
    };
    let botones = row()
        .gap(8.0)
        .items_center()
        .children((n > 0).then(|| {
            Button::new(t!("Ver"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| s.ir_a(crate::state::Pantalla::Compartir))
                .build(&l.k)
                .label(t!("Ver las carpetas que compartes"))
                .key("ver-carpetas")
        }))
        .child(
            Button::new(t!("Añadir una carpeta"))
                .on_press(|_: &mut State, tx: &mut Tx| carpetas::elegir(tx))
                .build(&l.k)
                .key("anadir-carpeta-compartida"),
        );
    super::ajustes::fila(l, t!("Carpetas que compartes"), &nota, botones)
}

/// Lo que se está dando ahora mismo, y cómo pararlo todo de una vez.
fn resumen(s: &State, l: &Lienzo) -> El {
    let suyas = &s.carpetas.foto.suyas;
    // Con todo entregado no hay nada que parar ni que seguir.
    let queda_algo = suyas.iter().any(|c| ficha::entregada(c).is_none());
    let en_marcha = s.carpetas.alguna_en_marcha();
    let (sube, gente) = suyas
        .iter()
        .fold((0, 0), |(v, g), c| (v + c.sube, g + c.gente));
    let dado: u64 = suyas.iter().map(|c| c.ficha.dado).sum();
    let mut dicho = Vec::new();
    if !queda_algo {
        dicho.push(t!("Todo entregado").to_owned());
    } else if !en_marcha {
        dicho.push(t!("Todo parado").to_owned());
    } else if gente > 0 {
        dicho.push(cuantos(gente, t!("persona dentro"), t!("personas dentro")));
        dicho.push(formato::velocidad(sube));
    } else {
        dicho.push(t!("Nadie dentro ahora").to_owned());
    }
    let total = (dado > 0).then(|| tf!("{} dados en total", formato::tamano(dado)));
    let mut renglones = vec![dicho.join(" · ")];
    match total {
        // En estrecho no cabe todo en uno.
        Some(total) if l.compacto => renglones.push(total),
        Some(total) => renglones[0].push_str(&format!(" · {total}")),
        None => {}
    }
    let boton = Button::new(crate::idioma::dicho(if en_marcha {
        t!("Parar todo")
    } else {
        t!("Seguir con todo")
    }))
    .variant(ButtonVariant::Ghost)
    .on_press(move |s: &mut State| carpetas::parar_todo(s, en_marcha))
    .build(&l.k)
    .key("parar-todo");
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .pb(4.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(grupo(l, t!("Lo que compartes")))
                .children(renglones.into_iter().map(|r| dato(l, r))),
        )
        .children(queda_algo.then_some(boton))
}

pub(super) fn cuantos(n: usize, uno: &str, varios: &str) -> String {
    format!(
        "{} {}",
        formato::cantidad(n as u64),
        if n == 1 { uno } else { varios }
    )
}

/// Cómo de grave es lo que se dice de una carpeta.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Peso {
    Bien,
    Espera,
    Pide,
    Quieta,
}

/// Qué le pasa a una carpeta, en una frase corta.
pub(crate) fn marcha(c: &Suya) -> (String, Peso) {
    if c.ficha.solo.is_some() {
        if let Some(cuando) = ficha::entregada(c) {
            let dia = formato::dia(cuando.cast_signed());
            return (tf!("Entregado el {dia}"), Peso::Bien);
        }
        match &c.marcha {
            Marcha::EnMarcha => return (t!("Esperando a que se lo lleve").to_owned(), Peso::Bien),
            Marcha::SinInvitados => {
                return (t!("La invitación ya no vale").to_owned(), Peso::Quieta);
            }
            Marcha::NoEsta => {
                return (
                    t!("El archivo ya no está en su sitio").to_owned(),
                    Peso::Pide,
                );
            }
            Marcha::Mirando => return (t!("Mirando el archivo").to_owned(), Peso::Espera),
            _ => {}
        }
    }
    match &c.marcha {
        Marcha::Parada => (t!("Parada").to_owned(), Peso::Quieta),
        Marcha::Mirando => (t!("Mirando la carpeta").to_owned(), Peso::Espera),
        Marcha::Entrando(n) => (tf!("Entrando en Tor, {n} %"), Peso::Espera),
        Marcha::Anunciando => (t!("Preparando la entrada").to_owned(), Peso::Espera),
        Marcha::EnMarcha => (t!("En marcha").to_owned(), Peso::Bien),
        Marcha::SinInvitados => (
            t!("Sin invitaciones: no entra nadie").to_owned(),
            Peso::Pide,
        ),
        Marcha::Preparando(van, de) => {
            let tanto = if *de == 0 { 0 } else { van * 100 / de };
            (tf!("Preparando los enlaces, {tanto} %"), Peso::Espera)
        }
        Marcha::SinVpn => (t!("Sin VPN no sale").to_owned(), Peso::Pide),
        Marcha::VpnCaida(_) => (t!("La VPN se ha caído: parada").to_owned(), Peso::Pide),
        Marcha::ElegirVpn(_) => (t!("Di por qué VPN sale").to_owned(), Peso::Pide),
        Marcha::PorElegir => (
            t!("En pausa hasta que elijas la VPN").to_owned(),
            Peso::Pide,
        ),
        Marcha::Vacia => (t!("No hay nada que pueda salir").to_owned(), Peso::Pide),
        Marcha::NoEsta => (
            t!("La carpeta ya no está en su sitio").to_owned(),
            Peso::Pide,
        ),
        Marcha::DiscoFuera(cual) => (tf!("Conecta el disco «{cual}»"), Peso::Pide),
        Marcha::Fallo(motivo) => (formato::mayuscula(motivo), Peso::Pide),
    }
}

pub(crate) fn llegada(s: &State, c: &DeOtro) -> (String, Peso) {
    match &c.llegada {
        Llegada::Quieta => (t!("Sin abrir").to_owned(), Peso::Quieta),
        Llegada::Entrando(n) => (tf!("Entrando en Tor, {n} %"), Peso::Espera),
        Llegada::Mirando => (t!("Llamando a su Mac").to_owned(), Peso::Espera),
        Llegada::Lista => (t!("Lista para descargar").to_owned(), Peso::Bien),
        Llegada::Bajando if c.baja > 0 => (formato::velocidad(c.baja), Peso::Bien),
        Llegada::Bajando => (t!("Buscando camino").to_owned(), Peso::Espera),
        Llegada::EnPausaAlli => (
            t!("Quien la comparte la tiene en pausa").to_owned(),
            Peso::Pide,
        ),
        Llegada::Parada => (t!("Parada a medias").to_owned(), Peso::Quieta),
        Llegada::Hecha(faltan) => {
            if *faltan > 0 {
                let que = cuantos(
                    *faltan,
                    t!("archivo ha cambiado"),
                    t!("archivos han cambiado"),
                );
                return (tf!("{que} y no ha llegado"), Peso::Pide);
            }
            let id = undaload_engines::store::carpetas::id_de_descarga(c.ficha.id);
            match s.verificaciones.get(&id) {
                Some(Verificacion::Hecha(r)) if !r.aislados.is_empty() => (
                    cuantos(
                        r.aislados.len(),
                        t!("archivo apartado por malware"),
                        t!("archivos apartados por malware"),
                    ),
                    Peso::Pide,
                ),
                Some(Verificacion::Hecha(_)) => {
                    (t!("Descargada y analizada").to_owned(), Peso::Bien)
                }
                Some(Verificacion::Analizando) => (
                    crate::descarga::por_donde_va(s, &id).map_or_else(
                        || t!("Analizando lo que ha llegado").to_owned(),
                        |cuantos| tf!("Analizando lo que ha llegado: {cuantos}"),
                    ),
                    Peso::Espera,
                ),
                Some(Verificacion::Fallo(_)) => (
                    t!("Descargada, pero no se ha podido analizar").to_owned(),
                    Peso::Pide,
                ),
                None => (
                    t!("Descargada, a la espera de analizarla").to_owned(),
                    Peso::Espera,
                ),
            }
        }
        Llegada::YaNoVale => (t!("La invitación ya no vale").to_owned(), Peso::Pide),
        Llegada::Fallo(motivo) => (motivo.clone(), Peso::Pide),
    }
}

pub(super) fn tinta_de(l: &Lienzo, peso: Peso) -> rune::Color {
    match peso {
        Peso::Bien | Peso::Espera => l.tk.tinta[1],
        Peso::Pide => l.tk.warn,
        Peso::Quieta => l.tk.tinta[2],
    }
}

/// Con quién se comparte, en pocas palabras.
pub(crate) fn con_quien(c: &Suya) -> String {
    if c.ficha.con == Con::Cualquiera {
        return t!("Con cualquiera").to_owned();
    }
    if c.ficha.solo.is_some() {
        let para = c.invitaciones.first().map(|(i, _)| i.nombre.as_str());
        return match para.filter(|n| !n.is_empty()) {
            Some(nombre) => tf!("Para {nombre}, una vez"),
            None => t!("Para una persona, una vez").to_owned(),
        };
    }
    let valen = c
        .invitaciones
        .iter()
        .filter(|(i, _)| ficha::vale(i))
        .count();
    match valen {
        0 => t!("Con nadie todavía").to_owned(),
        n => tf!("Con {}", cuantos(n, t!("invitación"), t!("invitaciones"))),
    }
}

/// Una fila de la lista: icono, nombre, dos renglones y lo que le pasa.
struct FilaDe<'a> {
    clave: String,
    elegida: bool,
    nombre: &'a str,
    debajo: String,
    estado: (String, Peso),
    avance: Option<(f32, String)>,
    boton: Option<El>,
    abrir: Abierta,
    dibujo: &'static rune::Icon,
}

fn fila(l: &Lienzo, f: FilaDe<'_>) -> El {
    let FilaDe {
        clave,
        elegida,
        nombre,
        debajo,
        estado: (estado, peso),
        avance,
        boton,
        abrir,
        dibujo,
    } = f;
    let suyo = undaload_idioma::frase(&estado);
    let dicho = format!("{nombre}. {suyo}. {debajo}");
    let textos = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(
            text(nombre.to_owned())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .truncate()
                .help_when_truncated(nombre.to_owned()),
        )
        .child(
            text(estado.clone())
                .font(l.k.ty.text_small)
                .color(tinta_de(l, peso))
                .wrap()
                .max_lines(2)
                .help_when_truncated(crate::idioma::dicho(estado)),
        )
        .children(avance.map(|(cuanto, cuenta)| {
            Progress::new(Some(cuanto))
                .height(3.0)
                .color(l.tk.accent_fill)
                .value_text(cuenta)
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Avance de {nombre}")))
                .my(3.0)
        }))
        .child(dato(l, debajo));
    let boton = boton.map(|b| b.mr(8.0));
    let zona = row()
        .key(format!("abrir-{clave}"))
        .grow(1.0)
        .min_w(0.0)
        .gap(12.0)
        .items_start()
        .py(12.0)
        .px(8.0)
        .radius(l.tk.r_ctl)
        .role("button")
        .label(crate::idioma::dicho(dicho))
        .on_press(move |s: &mut State| {
            let cual = (s.carpetas.abierta != Some(abrir)).then_some(abrir);
            carpetas::mirar(s, cual);
        })
        .child(el().pt(1.0).child(icon(dibujo, 20.0).color(l.tk.tinta[1])))
        .child(textos);
    // La señal de elegida es de la fila entera, con su botón dentro.
    let fila = row()
        .key(clave)
        .on_secondary_press(menus::al_pulsar(Sobre::Carpeta(abrir)))
        .w_full()
        .gap(4.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .child(zona)
        .children(boton);
    if elegida {
        fila.fill(l.tk.sel_bg())
    } else {
        fila.hover_fill(l.tk.fill[1])
    }
}

fn fila_suya(s: &State, l: &Lienzo, c: &Suya) -> El {
    let id = c.ficha.id;
    let mut debajo = vec![con_quien(c)];
    if c.salen > 0 && c.ficha.solo.is_none() {
        debajo.push(cuantos(c.salen, t!("archivo"), t!("archivos")));
    }
    if c.salen > 0 {
        debajo.push(formato::tamano(c.bytes));
    }
    let mut estado = marcha(c);
    if c.marcha == Marcha::EnMarcha && c.gente > 0 {
        let dentro = cuantos(c.gente, t!("persona dentro"), t!("personas dentro"));
        estado.0 = format!("{dentro} · {}", formato::velocidad(c.sube));
    }
    if c.esperan > 0 && estado.1 != Peso::Pide {
        estado = (
            cuantos(
                c.esperan,
                t!("archivo nuevo espera tu permiso"),
                t!("archivos nuevos esperan tu permiso"),
            ),
            Peso::Pide,
        );
    }
    let parada = c.ficha.parada;
    let (dibujo, dice) = if parada {
        (&icons::SEGUIR, t!("Seguir compartiendo"))
    } else {
        (&icons::PAUSAR, t!("Parar"))
    };
    let boton = IconButton::new(dibujo)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(rune_kit::ControlSize::Large)
        .dice(tf!("{dice} «{}»", c.ficha.nombre))
        .on_press(move |s: &mut State| carpetas::cambiar(s, id, move |c| c.parada = !parada))
        .build(&l.k)
        .key(format!("parar-carpeta-{id}"));
    let avance = match c.marcha {
        Marcha::Entrando(n) => Some((f32::from(n) / 100.0, tf!("{n} %"))),
        Marcha::Preparando(van, de) if de > 0 => {
            Some((van as f32 / de as f32, tf!("{} %", van * 100 / de)))
        }
        _ => None,
    };
    fila(
        l,
        FilaDe {
            clave: format!("carpeta-{id}"),
            elegida: s.carpetas.abierta == Some(Abierta::Suya(id)),
            nombre: &c.ficha.nombre,
            debajo: debajo.join(" · "),
            estado,
            avance,
            // Lo entregado no se para ni se sigue.
            boton: ficha::entregada(c).is_none().then_some(boton),
            abrir: Abierta::Suya(id),
            dibujo: if c.ficha.solo.is_some() {
                &icons::DOCUMENTO
            } else {
                &icons::CARPETA
            },
        },
    )
}

fn fila_de_otro(s: &State, l: &Lienzo, c: &DeOtro) -> El {
    let id = c.ficha.id;
    let mut debajo = Vec::new();
    let bajando = c.total > 0 && !matches!(c.llegada, Llegada::Hecha(_) | Llegada::Lista);
    if bajando {
        debajo.push(tf!(
            "{} de {}",
            formato::tamano(c.bytes),
            formato::tamano(c.total)
        ));
        debajo.push(tf!(
            "{} de {}",
            formato::cantidad(c.enteros),
            cuantos(c.cuantos as usize, t!("archivo"), t!("archivos"))
        ));
    } else if let Some(hay) = &c.escaparate {
        debajo.push(cuantos(hay.0.archivos.len(), t!("archivo"), t!("archivos")));
        debajo.push(formato::tamano(hay.0.hola.bytes));
    }
    // En estrecho, mientras baja, lo que importa es por dónde va.
    if let Some(caduca) = c.ficha.caduca.filter(|_| !(l.compacto && bajando)) {
        debajo.push(tf!("Hasta el {}", formato::dia(caduca.cast_signed())));
    }
    if debajo.is_empty() {
        debajo.push(t!("Por Tor, con tu invitación").to_owned());
    }
    let avance = bajando.then(|| {
        let tanto = c.bytes as f32 / c.total as f32;
        (tanto, tf!("{:.0} %", tanto * 100.0))
    });
    fila(
        l,
        FilaDe {
            clave: format!("recibida-{id}"),
            elegida: s.carpetas.abierta == Some(Abierta::DeOtro(id)),
            nombre: &c.ficha.nombre,
            debajo: debajo.join(" · "),
            estado: llegada(s, c),
            avance,
            boton: None,
            abrir: Abierta::DeOtro(id),
            dibujo: &icons::CARPETA,
        },
    )
}

/// Como `dato`, en los renglones que haga falta. `dato` acaba en puntos suspensivos aunque se le deje partir.
fn parrafo(l: &Lienzo, dicho: impl Into<String>) -> El {
    text(formato::juntas(&dicho.into()))
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[2])
        .wrap()
}
