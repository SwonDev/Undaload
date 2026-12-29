//! Detalle de una descarga: qué trae, quién la comparte y cómo pasarla a otra persona.

use std::time::SystemTime;

use crate::idioma::text;
use rune::{El, ScrollSpec, Tx, col, el, icon, row};
use rune_kit::{
    Button, ButtonVariant, Checkbox, ControlSize, IconButton, IconButtonVariant, Progress,
    TextInput,
};
use undaload_engines::detalle::{
    Archivo, Detalle, EnEd2k, EstadoRastreador, FalloRastreador, Par, Prioridad, Rastreador, Tramo,
};
use undaload_engines::rqbit::LimitesTorrent;
use undaload_engines::store::ReglaCompartir;
use undaload_engines::{EngineKind, EstadoDescarga};
use undaload_sources::texto::al_derecho;

use super::ajustes::{self, Hasta, Opciones, Topes};
use super::bloques::{self, Titulo, bloque, con_boton, superficie, titulado};
use super::descargas;
use super::marea::olita;
use super::piezas::{
    DIANA, Lado, SOBRA, a_su_columna, apagada, avance_largo, barra_de_ficha, dato, estado,
    ficha_con_barra, grupo, linea, margen, principal, sin_verse, ver,
};
use super::vidrio::{HACIA_ABAJO, desplegar};
use super::{Lienzo, Turno, por_turnos};
use crate::a_fondo;
use crate::descarga::{self, Hueco, Que, Situacion, Tinte};
use crate::entregar;
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::reproduccion::{self, Clase};
use crate::runtime;
use crate::state::{Fila, Pantalla, Plegado, State};
use crate::vista::piezas::Dice as _;

/// Archivos que se pintan como mucho; con miles, la lista completa no ayuda a nadie.
const MAX_ARCHIVOS: usize = 300;
/// A partir de aquí merece la pena poder filtrar.
const MUCHOS: usize = 12;
const MAX_PARES: usize = 30;
const MAX_OPINIONES: usize = 8;
const MAX_NOMBRES: usize = 5;

/// La ficha. `solo` es que ocupa la pantalla, y `sin_fila`, que su fila no se ve al lado.
pub fn columna(s: &State, l: &Lienzo, f: &Fila, solo: bool, sin_fila: bool) -> El {
    let barra = |l: &Lienzo| {
        barra_de_ficha(
            l,
            f.titulo(),
            f.nombre.clone(),
            solo.then_some(t!("Volver a las descargas")),
            |s, _| runtime::mirar(s, None),
        )
    };
    let se_va = s.yendose.se_va(&f.id);
    let detalle = s.detalle.as_ref().and_then(|d| d.as_ref().ok());
    let muchos = detalle.is_some_and(|d| d.archivos.len() >= MUCHOS);
    let mut cuerpo = col()
        .key("detalle-descarga")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(margen(l))
        .pt(4.0)
        .pb(24.0)
        .gap(18.0)
        .scroll(ScrollSpec::default())
        // En estrecho manda lo que se puede hacer: ahí cada renglón cuenta.
        // Con muchos archivos el alto es para ellos: su imagen ya está en la fila de al lado.
        .children((!sin_fila && !muchos).then(|| super::vistazo::de_descarga(s, l, f)))
        .children((!sin_fila).then(|| lo_de_su_fila(s, l, f)).flatten())
        .child(sin_verse(acciones(s, l, f), se_va))
        // Si su fila está al lado, ya dice cómo va; lo que ha ido mal se dice también aquí, que en la
        // fila puede no caber entero.
        .children(if sin_fila {
            // Al lado y no arriba: la ficha empieza por lo que se puede hacer.
            let icono = descargas::que_es(s, l, f, 40.0);
            let avance = avance(s, l, f).grow(1.0).min_w(0.0);
            Some(
                row()
                    .w_full()
                    .gap(14.0)
                    .items_center()
                    .child(icono)
                    .child(avance),
            )
        } else if va_mal(s, f) {
            Some(descargas::situacion_en_columna(s, l, f).key("que-va-mal"))
        } else {
            opinion_en_ficha(s, l, f)
        })
        .children(por_que_va_lenta(s, l, f))
        .children(por_tu_regla(s, l, f))
        .children(va_por_tor(s, l, f))
        .children(lo_que_se_hace(s, l, f))
        .children(
            s.cambiando
                .get(&f.id)
                .map(|haciendo| cambiando(s, l, f, haciendo)),
        );
    cuerpo = match &s.detalle {
        // De una que ya ha fallado no se está mirando nada: lo que hay que saber está encima.
        None if f.estado == EstadoDescarga::Error => cuerpo,
        None => cuerpo.child(
            row()
                .gap(10.0)
                .items_center()
                .child(olita(l))
                .child(dato(l, t!("Mirando cómo va"))),
        ),
        Some(Err(motivo)) => cuerpo.child(estado(l, &icons::ALERTA, motivo.clone(), l.tk.warn)),
        Some(Ok(d)) => {
            let mut c = cuerpo;
            c = c.children(comprobando(s, l, d));
            // Lo que dice la gente va antes que nada: puede ser que no convenga abrirlo.
            c = c.children(que_dicen(s, l, f, d));
            if !d.archivos.is_empty() {
                c = c.child(archivos(
                    s,
                    l,
                    (&d.archivos, &d.al_final),
                    // Solo el motor propio sabe bajar unos sí y otros no. Terminado, solo si queda
                    // alguno sin bajar: se puede pedir ahora, o volver a pedir si se quitó.
                    f.motor == EngineKind::Rqbit
                        && !reproduccion::con_malware(s, &f.id)
                        && !s.propias.contains(&f.id)
                        && (!f.terminada() || d.archivos.iter().any(|a| !a.elegido)),
                    // Lo suyo se queda como lo tiene.
                    s.propias.contains(&f.id),
                    f.motor,
                ));
            }
            c.children(lo_hecho(s, l, f, d))
                .children(control(s, l, f, d))
        }
    };
    let cuerpo = apagada(cuerpo.child(datos(s, l, f)), se_va);
    ficha_con_barra(l, barra, cuerpo)
}

/// Cómo va una que se está descargando, encima de lo que se puede hacer: lo de su fila y siempre de cuánto. Si algo va mal
/// ya se dice debajo, entero.
fn lo_de_su_fila(s: &State, l: &Lienzo, f: &Fila) -> Option<El> {
    let en_marcha = matches!(descarga::situacion(s, f), Situacion::Bajando);
    // Lo que mide la columna, menos sus márgenes.
    let cabe = s.ancho_detalle - 50.0;
    (en_marcha && !va_mal(s, f))
        .then(|| descargas::situacion_en(s, l, f, Hueco::Renglon, cabe, true).key("como-va"))
}

fn por_que_va_lenta(s: &State, l: &Lienzo, f: &Fila) -> Option<El> {
    let dicho = crate::lentitud::frase(s, f)?;
    Some(dato(l, dicho).key("por-que-va-lenta").max_lines(0))
}

/// Por qué está en su carpeta, si lo ha decidido una regla de la persona.
fn por_tu_regla(s: &State, l: &Lienzo, f: &Fila) -> Option<El> {
    let regla = s.preferencias.reglas.aplicadas.get(&f.id)?;
    Some(
        dato(l, tf!("Por tu regla: {}", formato::minuscula(regla)))
            .key("por-tu-regla")
            .max_lines(0),
    )
}

/// Una que nació por Tor y no ha acabado: que va por él, y cómo hacer que vaya más deprisa sin él.
fn va_por_tor(s: &State, l: &Lienzo, f: &Fila) -> Option<El> {
    let de_web = matches!(f.motor, EngineKind::Directa | EngineKind::Video);
    let por_tor = s.van_por_tor.contains(&f.id) || s.entorno.motores().nacio_por_tor(&f.id);
    if !de_web || f.terminada() || !por_tor {
        return None;
    }
    let (id, nombre) = (f.id.clone(), f.titulo().to_owned());
    Some(
        col()
            .key("va-por-tor")
            .w_full()
            .gap(6.0)
            .items_start()
            .child(
                dato(
                    l,
                    t!(
                        "Va por Tor: quien te la da no ve tu dirección. Por tu conexión va más rápido, pero la vería"
                    ),
                )
                .max_lines(0),
            )
            .child(
                Button::new(t!("Descargarla por mi conexión, más rápido"))
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut State| crate::por_la_normal::pasar(s, &id, &nombre))
                    .build(&l.k)
                    .key("bajarla-por-mi-conexion"),
            ),
    )
}

/// El cambio que tiene en marcha. Si se está llevando a otra carpeta, por dónde va y, mientras se pueda, la equis.
fn cambiando(s: &State, l: &Lienzo, f: &Fila, haciendo: &'static str) -> El {
    let marcha = s.moviendo.get(&f.id);
    let dicho = marcha.map_or_else(
        || haciendo.to_owned(),
        |m| crate::torrents::como_va_el_traslado(m),
    );
    let id = f.id.clone();
    let dejarlo = marcha.is_some_and(|m| m.se_puede_dejar()).then(|| {
        IconButton::new(&icons::QUITAR)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label(t!("Dejar de moverlo: sigue donde estaba"))
            .on_press(move |s: &mut State| crate::torrents::dejar_de_mover(s, &id))
            .build(&l.k)
            .key("dejar-de-mover")
    });
    let parte = marcha
        .filter(|m| !m.parada() && !m.rematando())
        .and_then(|m| m.parte());
    let frase = row()
        .w_full()
        .min_h(l.k.text_size(24.0))
        .gap(10.0)
        .items_center()
        .children(parte.is_none().then(|| olita(l)))
        // VoiceOver dice qué se está haciendo, y no cada tanto por ciento.
        .child(
            el().live_region(rune::LiveRegion::Polite)
                .label(crate::idioma::dicho(haciendo))
                .child(dato(l, dicho).font_features([(*b"tnum", 1)])),
        )
        .children(dejarlo);
    col()
        .key("cambiando")
        .w_full()
        .gap(6.0)
        .child(frase)
        .children(parte.map(|parte| avance_largo(s, l, parte, haciendo)))
}

/// El trabajo que se ha pedido desde su menú: por dónde va, con su botón de parar, y en qué ha quedado.
fn lo_que_se_hace(s: &State, l: &Lienzo, f: &Fila) -> Option<El> {
    let suyo = s.encargos.iter().rev().find(|e| {
        e.pasos.iter().any(|p| p.id == f.id)
            // Los que se piden hablando se ven en su conversación.
            && !s.mensajes.iter().any(|m| m.encargo == Some(e.id))
    })?;
    Some(super::encargo::tarjeta(s, l, suyo))
}

/// Lo que cuentan quienes ya tienen el archivo: en eD2k es la forma de reconocer uno falso.
fn que_dicen(s: &State, l: &Lienzo, f: &Fila, d: &Detalle) -> Option<El> {
    let nota = nota_de(s);
    if d.opiniones.is_empty() && d.nombres.len() < 2 && nota.is_none() {
        return None;
    }
    let mut lista = superficie(l).py(12.0).gap(8.0);
    let notas: Vec<u8> = d.opiniones.iter().filter_map(|o| o.nota).collect();
    if !notas.is_empty() {
        let falsos = notas.iter().filter(|n| **n == 1).count();
        let media = notas.iter().map(|n| f64::from(*n)).sum::<f64>() / notas.len() as f64;
        let votos = if notas.len() == 1 {
            t!("voto")
        } else {
            t!("votos")
        };
        lista = lista
            .children((falsos > 0).then(|| {
                let texto = if falsos == 1 {
                    t!("Una persona dice que es falso o está roto").to_owned()
                } else {
                    tf!("{falsos} personas dicen que es falso o está roto")
                };
                estado(l, &icons::ALERTA, texto, l.tk.warn)
            }))
            .child(dato(
                l,
                tf!(
                    "Nota media: {} de 5 ({} {votos})",
                    formato::decimal(media),
                    notas.len()
                ),
            ));
    }
    lista = lista.children(
        d.opiniones
            .iter()
            .filter(|o| !o.texto.is_empty())
            .take(MAX_OPINIONES)
            .map(|o| {
                text(tf!("«{}»", al_derecho(&o.texto)))
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .wrap_anywhere()
                    .max_lines(3)
            }),
    );
    if d.nombres.len() > 1 {
        lista = lista
            .child(grupo(l, t!("Con qué nombres lo comparten")).pt(4.0))
            .children(d.nombres.iter().take(MAX_NOMBRES).map(|(nombre, cuantos)| {
                let nombre = al_derecho(nombre);
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        dato(l, nombre.clone())
                            .color(l.tk.tinta[1])
                            .elide_middle()
                            .help_when_truncated(nombre.clone())
                            .grow(1.0)
                            .min_w(0.0),
                    )
                    .child(dato(l, formato::cantidad(*cuantos)).font_features([(*b"tnum", 1)]))
            }));
    }
    if let Some(nota) = nota {
        let id = f.id.clone();
        let dicho = a_fondo::lo_dicho(s).1;
        let verbo = if dicho.is_empty() {
            t!("Añadir un comentario")
        } else {
            t!("Cambiar tu comentario")
        };
        lista = lista
            .child(elegir_uno(s, l, &nota))
            .children(
                (!dicho.is_empty()).then(|| dato(l, tf!("Has dicho: «{dicho}»")).max_lines(0)),
            )
            .child(
                row().child(
                    Button::new(crate::idioma::dicho(verbo))
                        .control_size(rune_kit::ControlSize::Small)
                        .on_press(move |s: &mut State| a_fondo::pedir_comentario(s, &id))
                        .build(&l.k)
                        .key("comentar"),
                ),
            );
    }
    Some(titulado(l, t!("Lo que dice la gente"), lista))
}

/// La de «Pausar» o «Continuar», según sea o no lo primero.
fn clave_de_marcha(mejor: Option<Que>) -> String {
    if mejor == Some(Que::Marcha) {
        clave_de(Que::Marcha)
    } else {
        "pausar-descarga".to_owned()
    }
}

/// Qué se puede hacer con ella: lo principal, lleno; lo demás, al lado o debajo.
fn acciones(s: &State, l: &Lienzo, f: &Fila) -> El {
    let icono = |icono: &'static rune::Icon, dice: String| {
        IconButton::new(icono)
            .variant(IconButtonVariant::Neutral)
            .control_size(ControlSize::Large)
            .dice(dice)
    };
    let opciones = descarga::opciones(s, f);
    let nombre = |que: Que| {
        let o = descarga::ofrece(&opciones, que)?;
        Some(o.nombre.trim_end_matches('…').to_owned())
    };
    let hace = |que: Que| {
        let id = f.id.clone();
        move |s: &mut State, tx: &mut Tx| {
            entregar::hacer(s, &id, que, tx);
            // Pausar y continuar cambian de sitio: con el teclado, el foco va con ellos.
            if que == Que::Marcha
                && tx.focus_visible()
                && let Some(f) = s.fila_por_id(&id)
            {
                let mejor = descarga::lo_que_toca(s, &f, &descarga::opciones(s, &f));
                tx.focus(clave_de_marcha(mejor), true);
            }
        }
    };
    let mejor = descarga::lo_que_toca(s, f, &opciones);
    // Si cambia el principal, unos botones relevan a otros: nunca se leen dos en un sitio.
    let juntas = mejor.map(clave_de).unwrap_or_default();
    let mut fila = row().w_full().gap(8.0).items_center();
    if let Some(que) = mejor
        && let Some(nombre) = nombre(que)
    {
        let boton = ver(nombre.clone())
            .control_size(ControlSize::Large)
            .skin(principal(&l.k, &l.tk));
        fila = fila.child(
            boton
                .on_press(hace(que))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("{nombre} esta descarga")))
                .key(clave_de(que))
                // A lo ancho, como en la ficha de Buscar y en la de la Biblioteca.
                .grow(1.0)
                .min_w(0.0),
        );
        if let Some(clase) = reproduccion::que_ver(s, f)
            && que == Que::Ver
            && reproduccion::hay_tele(s)
        {
            let tele = f.id.clone();
            let dice = match clase {
                Clase::Video => t!("En la tele: ver esta descarga en una tele de casa"),
                Clase::Audio => t!("En la tele: escuchar esta descarga en una tele o un altavoz"),
            };
            fila = fila.child(
                icono(&icons::TELE, dice.to_owned())
                    .on_press(move |s: &mut State| {
                        s.tele_dicha = None;
                        reproduccion::ver_descarga(s, &tele, true);
                    })
                    .build(&l.k)
                    .key("ver-en-la-tele"),
            );
        }
    }
    // Con un aviso por delante lo primero es otra cosa, pero su fila la sigue ofreciendo: aquí también.
    if let Some(que) = descarga::como_se_usa(s, f, &opciones).filter(|q| Some(*q) != mejor)
        && let Some(nombre) = nombre(que)
    {
        fila = fila.child(
            Button::new(crate::idioma::dicho(&nombre))
                .control_size(ControlSize::Large)
                .on_press(hace(que))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("{nombre} esta descarga")))
                .key(clave_de(que)),
        );
    }
    if mejor != Some(Que::Marcha)
        && let Some((nombre, orden)) = descarga::marcha(s, f)
        && descarga::ofrece(&opciones, Que::Marcha).is_some()
        // Con un botón que arregla la causa, repetirlo igual no sirve: queda en el menú, como en su fila.
        && (f.estado != EstadoDescarga::Error || descarga::salida::con_reintentar(s, f))
    {
        let dice = tf!("{nombre} esta descarga");
        // Reintentar se dice con palabras, como en su fila.
        let boton = if f.estado == EstadoDescarga::Error {
            Button::new(crate::idioma::dicho(nombre))
                .control_size(ControlSize::Large)
                .on_press(hace(Que::Marcha))
                .build(&l.k)
                .label(crate::idioma::dicho(dice))
        } else {
            icono(descargas::icono_de_marcha(nombre, orden), dice)
                .on_press(hace(Que::Marcha))
                .build(&l.k)
        };
        fila = fila.child(boton.key(clave_de_marcha(mejor)));
    }
    let id = f.id.clone();
    let fila = fila.child(
        IconButton::new(&icons::MAS_OPCIONES)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Large)
            .dice(t!("Más opciones de esta descarga"))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                // La de su fila lleva otra clave: el menú sale del botón que se ha pulsado.
                entregar::abrir_menu(s, &id, "ficha-mas-descarga", tx);
            })
            .build(&l.k)
            .key("ficha-mas-descarga"),
    );
    col().key("acciones-ficha").w_full().child(por_turnos(
        fila.key(format!("acciones-{}-{juntas}", f.id)),
        Turno::Releva,
        s.oceano.quieto.get(),
    ))
}
/// La clave de su botón en la ficha.
fn clave_de(que: Que) -> String {
    match que {
        Que::Marcha => "seguir-descarga".to_owned(),
        que => format!("{}-descarga", que.clave()),
    }
}

/// ¿Hay algo que conviene leer entero?
fn va_mal(s: &State, f: &Fila) -> bool {
    crate::opinion::alerta(s, &f.id)
        || descarga::frases(s, f, Hueco::Columna)
            .iter()
            .any(|frase| matches!(frase.tinte, Tinte::Aviso | Tinte::Mal))
}

/// Cuando la fila está al lado y no hay avisos, enseña la opinión de Undine si la hay.
fn opinion_en_ficha(s: &State, l: &Lienzo, f: &Fila) -> Option<El> {
    if !f.terminada() {
        return None;
    }
    let op = crate::opinion::si_avisa(s.opiniones.get(&f.id))?;
    Some(descargas::opinion_linea(l, op))
}

/// Cómo va, cuando la ficha es lo único que se ve.
fn avance(s: &State, l: &Lienzo, f: &Fila) -> El {
    col()
        .key("avance")
        .w_full()
        .gap(6.0)
        .children(descarga::con_avance(s, f).then(|| descargas::barra(l, f)))
        .child(descargas::situacion_en_columna(s, l, f))
}

/// Lo que ha compartido y dónde está.
fn lo_hecho(s: &State, l: &Lienzo, f: &Fila, d: &Detalle) -> Option<El> {
    let mut datos: Vec<(&str, String)> = Vec::new();
    let siempre = d.ajustes.as_ref().map(|a| a.subido).filter(|n| *n > 0);
    if let Some(n) = f.subido.max(siempre) {
        datos.push((t!("Subido"), formato::tamano(n)));
    }
    if let Some(ratio) = d.ratio {
        datos.push((
            t!("Has subido"),
            // Corto a propósito: «descargado» no cabe en su renglón.
            tf!("{} veces lo bajado", formato::decimal(ratio)),
        ));
    }
    if descarga::ya_no_se_comparte(f) {
        let dicho = if f.espera_turno {
            t!("Espera su turno para compartirse")
        } else {
            t!("Ya no se comparte")
        };
        datos.push((t!("Ahora"), dicho.to_owned()));
    }
    if let Some(como) = d.en_ed2k {
        datos.push((t!("Ahora"), en_ed2k(como)));
    }
    if f.motor == EngineKind::Video
        && let Some(dentro) = s.entorno.motores().videos().and_then(|v| v.dentro(&f.id))
    {
        datos.extend(super::pagina::lo_de_dentro(&dentro));
    }
    if let Some(carpeta) = &d.carpeta {
        datos.push((t!("Está en"), formato::ruta_visible(carpeta)));
    }
    (!datos.is_empty()).then(|| {
        let pares = datos.iter().map(|(que, valor)| bloques::par(l, que, valor));
        bloque(l, t!("Reparto y carpeta"), pares)
    })
}

/// Si una de eD2k terminada está entre lo que se comparte, con lo que consta: que otros la encuentren no lo dice nadie.
fn en_ed2k(como: EnEd2k) -> String {
    match como {
        EnEd2k::Compartida {
            pedida,
            enviando,
            esperan,
        } => {
            let n = formato::cantidad;
            let partes: Vec<String> = [
                match pedida {
                    0 => None,
                    1 => Some(t!("pedida 1 vez").to_owned()),
                    _ => Some(tf!("pedida {} veces", n(pedida))),
                },
                (enviando > 0).then(|| tf!("{} descargándola ahora", n(enviando.into()))),
                (esperan > 0).then(|| tf!("{} esperando", n(esperan.into()))),
            ]
            .into_iter()
            .flatten()
            .collect();
            if partes.is_empty() {
                return t!("La compartes; nadie la ha pedido todavía").to_owned();
            }
            tf!("La compartes: {}", partes.join(", "))
        }
        EnEd2k::SinRed => t!("No se comparte: eD2k está sin conexión").to_owned(),
        EnEd2k::Volviendo => t!("No se comparte: se vuelve a mirar sola").to_owned(),
        EnEd2k::NoLaRecoge => t!("No se comparte: eD2k no la recoge").to_owned(),
        EnEd2k::Fuera => t!("No se comparte: está fuera de la carpeta de eD2k").to_owned(),
    }
}

fn tabla(l: &Lienzo, datos: Vec<(&str, String)>) -> El {
    let mut tabla = col().w_full();
    for (i, (etiqueta, valor)) in datos.into_iter().enumerate() {
        if i > 0 {
            tabla = tabla.child(linea(l));
        }
        tabla = tabla.child(bloques::par(l, etiqueta, &valor));
    }
    tabla
}

/// De eD2k se sabe quién la tiene, no con quién se está conectado.
fn quienes(s: &State, f: &Fila, n: u32) -> (&'static str, String) {
    let cuantos = formato::cantidad(u64::from(n));
    if f.motor != EngineKind::Amule {
        return (t!("Conectados"), cuantos);
    }
    let enviando = s.ed2k.get(&f.id).and_then(|d| d.enviando);
    let detras = match enviando {
        Some(e) if e > 0 => tf!(" · {} enviando", formato::cantidad(u64::from(e))),
        _ => String::new(),
    };
    (t!("Fuentes"), format!("{cuantos}{detras}"))
}

/// Lo que solo mira quien quiere saber más.
fn datos(s: &State, l: &Lienzo, f: &Fila) -> El {
    plegado(s, l, Plegado::Datos, || {
        let mut datos = vec![(t!("Nombre original"), al_derecho(&f.nombre))];
        let como_viene = f.como_viene();
        if !como_viene.is_empty() {
            // Nadie lo ha mirado por dentro: es lo que dice quien le puso el nombre.
            datos.push((t!("Según su nombre"), como_viene.join(" · ")));
        }
        if let Some(grupo) = undaload_sources::rotulo::leer(&f.nombre).and_then(|r| r.grupo) {
            datos.push((t!("Digitalizado por"), grupo));
        }
        let tecnica = reproduccion::tecnica::de_la_descarga(s, f);
        let tecnica = tecnica.and_then(|r| s.cine.tecnicas.de(&r));
        if let Some(t) = tecnica {
            datos.push((t!("Por dentro"), reproduccion::tecnica::resumen(t)));
        } else if let Some(Some(m)) = s.medidas.get(&f.id) {
            datos.push((t!("Imagen"), format!("{} × {}", m.ancho, m.alto)));
            let mut idiomas: Vec<String> = m
                .idiomas
                .iter()
                .map(|i| reproduccion::nombre_de_idioma(i))
                .collect();
            idiomas.dedup();
            if !idiomas.is_empty() {
                datos.push((t!("Sonido"), idiomas.join(", ")));
            }
        }
        if let Some(total) = f.tamano {
            datos.push((t!("Tamaño"), formato::tamano(total)));
        }
        if let Some(v) = f.subida.filter(|v| *v > 0) {
            datos.push((t!("Subiendo a"), formato::velocidad(v)));
        }
        if let Some(n) = f.pares {
            datos.push(quienes(s, f, n));
        }
        datos.push((t!("Se descarga por"), ajustes::motor(f.motor).to_owned()));
        let mut todo = col().w_full().gap(16.0).child(tabla(l, datos));
        if let Some(Ok(d)) = &s.detalle {
            if !d.tira.is_empty() && !f.terminada() {
                todo = todo.child(tira(l, &d.tira));
            }
            if !d.pares.is_empty() {
                todo = todo.child(pares(l, f, &d.pares));
            }
            if !d.rastreadores.is_empty() {
                todo = todo.child(rastreadores(s, l, f, d));
            }
        }
        todo
    })
}

/// Un apartado que se abre al pulsar su título. Se queda como se deje al cambiar de descarga.
fn plegado(s: &State, l: &Lienzo, cual: Plegado, dentro: impl FnOnce() -> El) -> El {
    let abierto = s.desplegados.contains(&cual);
    let titulo = row()
        .key(cual.clave())
        .role("button")
        .label(crate::idioma::dicho(cual.titulo()))
        .expanded(abierto)
        .mx(-8.0)
        .px(8.0)
        .my(4.0)
        .py(8.0)
        .gap(6.0)
        .items_center()
        .self_stretch()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[0])
        .press_fill(l.tk.fill[2])
        .on_press(move |s: &mut State| {
            if !s.desplegados.remove(&cual) {
                s.desplegados.insert(cual);
            }
        })
        .child(
            icon(&icons::DESPLEGAR, 14.0)
                .color(l.tk.tinta[2])
                .rotate(if abierto {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                }),
        )
        .child(grupo(l, cual.titulo()));
    // Lo de dentro espera a que se aparte lo de debajo.
    let turno = |pieza: El| por_turnos(pieza, Turno::Aparta, s.oceano.quieto.get());
    turno(
        superficie(l)
            .key(format!("bloque-{}", cual.clave()))
            .child(titulo)
            .children(abierto.then(|| {
                turno(
                    el().key("dentro-del-plegado")
                        .w_full()
                        .pb(12.0)
                        .child(dentro().w_full()),
                )
            })),
    )
}

/// El avance de la comprobación del disco, mientras dura.
fn comprobando(s: &State, l: &Lienzo, d: &Detalle) -> Option<El> {
    let hecho = d.comprobando?;
    let dicho = tf!("Comprobando los datos del disco: {hecho:.0} %");
    Some(
        col()
            .key("comprobando")
            .w_full()
            .gap(6.0)
            .child(dato(l, dicho.clone()))
            .child(avance_largo(s, l, (hecho / 100.0) as f32, dicho)),
    )
}

/// Cuándo deja de compartirse el torrent abierto y sus límites, como opciones para elegir.
fn opciones(s: &State) -> Vec<Opciones> {
    let Some(Ok(d)) = &s.detalle else {
        return Vec::new();
    };
    let Some(ajustes) = d.ajustes.as_ref() else {
        return las_de_los_demas(s, d);
    };
    let topes = topes_de(ajustes.regla);
    let (regla, actual) = reglas(ajustes.regla);
    let kib = |limite: Option<std::num::NonZeroU32>| limite.map_or(0, |v| v.get() / 1024);
    let (bajada, ib) = ajustes::velocidades(kib(ajustes.limites.bajada));
    let (subida, is) = ajustes::velocidades(kib(ajustes.limites.subida));
    let ademas = topes.filter(|t| t.hay()).map(|t| {
        let (hay, actual) = t.ofrece_ademas();
        Opciones {
            clave: "torrent-regla-ademas",
            nombre: *ajustes::ADEMAS,
            valores: hay.into_iter().map(ajustes::nombre_de_ademas).collect(),
            actual,
            elegir: |s, i| {
                if let Some(id) = s.descarga_abierta.clone() {
                    let puestos = topes_puestos(s);
                    let regla = regla_de(puestos, |t| t.con_ademas(t.ofrece_ademas().0[i]));
                    crate::torrents::fijar_regla(s, &id, regla);
                }
            },
        }
    });
    let mut todas = vec![
        Opciones {
            clave: "torrent-regla",
            nombre: t!("Dejar de compartir"),
            valores: regla,
            actual,
            elegir: |s, i| {
                let Some(id) = s.descarga_abierta.clone() else {
                    return;
                };
                // La primera es la de Ajustes, y luego las mismas que allí.
                let regla = match i.checked_sub(1) {
                    None => ReglaCompartir::General,
                    Some(i) => regla_de(topes_puestos(s), |t| t.con(t.ofrece().0[i])),
                };
                crate::torrents::fijar_regla(s, &id, regla);
            },
        },
        Opciones {
            clave: "torrent-bajada",
            nombre: t!("Descarga máxima"),
            valores: ajustes::con_otra(bajada),
            actual: ib,
            elegir: |s, i| limitar(s, i, true),
        },
        Opciones {
            clave: "torrent-subida",
            nombre: t!("Subida máxima"),
            valores: ajustes::con_otra(subida),
            actual: is,
            elegir: |s, i| limitar(s, i, false),
        },
    ];
    if let Some(ademas) = ademas {
        todas.insert(1, ademas);
    }
    todas
}

/// Lo que se le puede cambiar a una que no es un torrent, mientras no esté entera.
fn las_de_los_demas(s: &State, d: &Detalle) -> Vec<Opciones> {
    let abierta = s.descarga_abierta.as_deref();
    let Some(f) = abierta
        .and_then(|id| s.fila_por_id(id))
        .filter(|f| !f.terminada())
    else {
        return Vec::new();
    };
    match (f.motor, d.limite, d.prioridad) {
        (EngineKind::Directa | EngineKind::Video, Some(limite), _) => {
            let (valores, actual) = ajustes::velocidades(limite.map_or(0, |v| v.get() / 1024));
            vec![Opciones {
                clave: "torrent-bajada",
                nombre: t!("Descarga máxima"),
                valores: ajustes::con_otra(valores),
                actual,
                elegir: |s, i| limitar(s, i, true),
            }]
        }
        (EngineKind::Amule, _, Some(puesta)) => vec![Opciones {
            clave: "ed2k-prioridad",
            nombre: t!("Cuándo se atiende"),
            valores: Prioridad::TODAS
                .map(|p| a_fondo::nombre_de(p).to_owned())
                .to_vec(),
            actual: Prioridad::TODAS
                .iter()
                .position(|p| *p == puesta)
                .unwrap_or(0),
            elegir: |s, i| {
                if let Some(id) = s.descarga_abierta.clone() {
                    a_fondo::priorizar(s, &id, Prioridad::TODAS[i]);
                }
            },
        }],
        _ => Vec::new(),
    }
}

/// La nota que se le pone a un archivo de eD2k.
fn nota_de(s: &State) -> Option<Opciones> {
    let id = s.descarga_abierta.as_deref()?;
    let f = s.fila_por_id(id)?;
    let hay_que_decir = f.motor == EngineKind::Amule && (f.terminada() || f.progreso > 0.0);
    hay_que_decir.then(|| Opciones {
        clave: "ed2k-nota",
        nombre: t!("Tu nota"),
        valores: a_fondo::NOTAS.map(str::to_owned).to_vec(),
        actual: usize::from(a_fondo::lo_dicho(s).0),
        elegir: |s, i| {
            if let Some(id) = s.descarga_abierta.clone() {
                a_fondo::poner_nota(s, &id, i as u8);
            }
        },
    })
}

/// Las dos cosas por las que se deja de compartir este torrent; nada si va como diga Ajustes.
fn topes_de(regla: ReglaCompartir) -> Option<Topes> {
    match regla {
        ReglaCompartir::General => None,
        ReglaCompartir::Siempre => Some(Topes::default()),
        ReglaCompartir::Propia { ratio, tiempo } => Some(Topes {
            veces: ratio,
            tiempo,
        }),
    }
}

fn topes_puestos(s: &State) -> Topes {
    let ajustes = match &s.detalle {
        Some(Ok(d)) => d.ajustes.as_ref(),
        _ => None,
    };
    ajustes.and_then(|a| topes_de(a.regla)).unwrap_or_default()
}

fn regla_de(puestos: Topes, cambio: impl FnOnce(Topes) -> Topes) -> ReglaCompartir {
    let nuevos = cambio(puestos);
    if !nuevos.hay() {
        return ReglaCompartir::Siempre;
    }
    ReglaCompartir::Propia {
        ratio: nuevos.veces,
        tiempo: nuevos.tiempo,
    }
}

/// Los nombres de las reglas y cuál es la puesta.
fn reglas(regla: ReglaCompartir) -> (Vec<String>, usize) {
    let puestos = topes_de(regla);
    let (hay, i) = puestos.unwrap_or_default().ofrece();
    let mut nombres = vec![t!("Como en Ajustes").to_owned()];
    nombres.extend(hay.into_iter().map(Hasta::nombre));
    (nombres, puestos.map_or(0, |_| i + 1))
}

fn limitar(s: &mut State, i: usize, bajada: bool) {
    let (Some(id), Some(Ok(d))) = (s.descarga_abierta.clone(), &s.detalle) else {
        return;
    };
    let puestos = d.ajustes.as_ref().map(|a| a.limites);
    let solo_bajada = || {
        d.limite.map(|bajada| LimitesTorrent {
            bajada,
            subida: None,
        })
    };
    let Some(mut limites) = puestos.or_else(solo_bajada) else {
        return;
    };
    let campo = if bajada {
        &mut limites.bajada
    } else {
        &mut limites.subida
    };
    let actual = campo.map_or(0, |v| v.get() / 1024);
    let Some(kib) = ajustes::velocidades(actual).0.get(i).copied() else {
        let cual = crate::velocidad::Cual::De { id, bajada };
        return crate::velocidad::pedir(s, cual, actual);
    };
    *campo = std::num::NonZeroU32::new(kib * 1024);
    crate::torrents::fijar_limites(s, &id, limites);
}

/// Las listas de sus desplegables, por encima de todo.
pub(super) fn capas(s: &State, l: &Lienzo, capas: &mut Vec<El>) {
    if s.pantalla == Pantalla::Descargas && s.desplegados.contains(&Plegado::Torrent) {
        for o in opciones(s) {
            desplegar(l, capas, HACIA_ABAJO, |k, capas| {
                ajustes::selector(s, l, &o).build_overlay(k, capas);
            });
        }
    }
    if s.pantalla == Pantalla::Descargas
        && let Some(o) = nota_de(s)
    {
        desplegar(l, capas, HACIA_ABAJO, |k, capas| {
            ajustes::selector(s, l, &o).build_overlay(k, capas);
        });
    }
}

/// Lo que se puede cambiar de esta en particular.
fn control(s: &State, l: &Lienzo, f: &Fila, d: &Detalle) -> Option<El> {
    let opciones = opciones(s);
    (!opciones.is_empty()).then(|| {
        plegado(s, l, Plegado::Torrent, || {
            if d.ajustes.is_some() {
                ajustes_torrent(s, l, f, d, &opciones)
            } else {
                ajustes_sueltos(s, l, f, &opciones)
            }
        })
    })
}

/// Una etiqueta y, debajo, su desplegable: la columna es estrecha.
fn elegir_uno(s: &State, l: &Lienzo, o: &Opciones) -> El {
    col()
        .key(format!("opcion-{}", o.clave))
        .w_full()
        .py(8.0)
        .gap(6.0)
        .child(text(o.nombre).font(l.k.ty.ui).color(l.tk.tinta[0]))
        .child(
            ajustes::selector(s, l, o)
                // Lo que mide la columna, menos sus márgenes.
                .width(if l.compacto {
                    l.ancho - 2.0 * (margen(l) + bloques::DENTRO + 1.0)
                } else {
                    s.ancho_detalle - 50.0 - 2.0 * bloques::DENTRO
                })
                .build_trigger(&l.k),
        )
}

fn ajustes_sueltos(s: &State, l: &Lienzo, f: &Fila, opciones: &[Opciones]) -> El {
    let caja = col()
        .key("control-torrent")
        .w_full()
        .children(opciones.iter().map(|o| elegir_uno(s, l, o)));
    if f.motor != EngineKind::Amule {
        return caja;
    }
    caja.child(
        text(t!(
            "eD2k no deja poner un límite a una sola: vale el que tengas para todo"
        ))
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[2])
        .wrap()
        .w_full()
        .pt(8.0),
    )
}

/// El aire a los lados de dos botones que van juntos en la columna de fábrica: con el de siempre, el segundo baja un
/// renglón y se lleva a los demás.
const JUSTO: f32 = 8.0;

fn ajustes_torrent(s: &State, l: &Lienzo, f: &Fila, d: &Detalle, opciones: &[Opciones]) -> El {
    let mut caja = col().key("control-torrent").w_full();
    let propia = s.propias.contains(&f.id);
    // De lo suyo no se baja nada, y ninguna regla lo pararía.
    for o in opciones
        .iter()
        .filter(|o| !propia || o.clave == "torrent-subida")
    {
        caja = caja.child(elegir_uno(s, l, o)).child(linea(l));
    }
    // Mientras se comprueba o cambia algo no se puede mover ni volver a comprobar.
    let ocupado = d.comprobando.is_some() || s.cambiando.contains_key(&f.id);
    let boton = |nombre: &str, clave: &'static str| {
        Button::new(crate::idioma::dicho(nombre))
            .control_size(rune_kit::ControlSize::Small)
            .disabled(ocupado)
            .build(&l.k)
            .key(clave)
    };
    let (comprobar, rastrear, mover) = (f.id.clone(), f.id.clone(), f.id.clone());
    let suelto = f.id.clone();
    let con_rastreadores = !d.privado;
    let de_ella = descarga::opciones(s, f);
    let en_orden = descarga::ofrece(&de_ella, Que::Orden).map(|o| {
        let id = f.id.clone();
        boton(&o.nombre, "en-orden-descarga").px(JUSTO).on_press(
            move |s: &mut State, tx: &mut Tx| {
                entregar::hacer(s, &id, Que::Orden, tx);
            },
        )
    });
    let comprobar = boton(*descarga::COMPROBAR_TROZOS, "comprobar-datos")
        .on_press(move |s: &mut State| crate::torrents::comprobar(s, &comprobar));
    let comprobar = if en_orden.is_some() {
        comprobar.px(JUSTO)
    } else {
        comprobar
    };
    caja = caja.child(
        row()
            .w_full()
            .pt(10.0)
            .gap(8.0)
            .flex_wrap()
            .children(en_orden)
            .child(comprobar)
            .children((!propia).then(|| {
                boton(t!("Mover a otra carpeta"), "mover-datos").on_press(
                    move |_: &mut State, tx: &mut Tx| crate::torrents::mover(tx, mover.clone()),
                )
            }))
            .children(con_rastreadores.then(|| {
                boton(t!("Añadir rastreadores"), "anadir-rastreadores").on_press(
                    move |s: &mut State| crate::torrents::abrir_rastreadores(s, &rastrear),
                )
            }))
            .child(boton(t!("Guardar .torrent"), "guardar-torrent").on_press(
                move |s: &mut State, tx: &mut Tx| a_fondo::guardar_torrent(s, &suelto, tx),
            )),
    );
    // Entera, en las líneas que haga falta: `dato` la cortaría en estrecho.
    let nota = |texto: &str| {
        text(texto)
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[2])
            .wrap()
            .w_full()
            .pt(8.0)
    };
    if propia {
        let parada = matches!(descarga::situacion(s, f), Situacion::SuyaParada(_));
        caja = caja.child(nota(if parada {
            t!("Es tuyo: tus archivos se quedan donde los tienes, sin tocarlos")
        } else {
            t!("Es tuyo: se comparte hasta que lo quites, y tus archivos se quedan donde los tienes, sin \
             tocarlos")
        }));
    }
    if !con_rastreadores {
        caja = caja.child(nota(t!("Es privado: solo usa su propio rastreador")));
    }
    caja
}

/// Con casillas mientras quede algo por bajar; si está todo, solo la lista.
fn archivos(
    s: &State,
    l: &Lienzo,
    (archivos, al_final): (&[Archivo], &[usize]),
    elegibles: bool,
    propia: bool,
    motor: EngineKind,
) -> El {
    let encabezado = match archivos.len() {
        0 => Titulo::from(t!("Archivos")),
        1 => Titulo::from(t!("Archivo")),
        n => (t!("Archivos"), n).into(),
    };
    let nombrar = (motor == EngineKind::Rqbit && !propia).then(|| {
        Button::new(if archivos.len() == 1 {
            t!("Cambiar el nombre")
        } else {
            t!("Cambiar nombres")
        })
        .control_size(rune_kit::ControlSize::Small)
        .variant(rune_kit::ButtonVariant::Ghost)
        .on_press(crate::nombres::pedir)
        .build(&l.k)
        .key("cambiar-los-nombres")
    });
    let mut lista = superficie(l).py(6.0).gap(2.0);
    let con_filtro = archivos.len() >= MUCHOS;
    let buscado = formato::llano(s.filtro_archivos.text.trim());
    let visibles: Vec<&Archivo> = if con_filtro {
        que_coinciden(archivos, &buscado)
    } else {
        archivos.iter().collect()
    };
    if con_filtro {
        lista = lista.child(filtro(s, l, &visibles, elegibles, !buscado.is_empty()));
    }
    let con_casilla = elegibles && archivos.len() > 1;
    // Con un solo vídeo, «Ver» ya está arriba, con el nombre de la obra.
    let que_ver = archivos
        .iter()
        .filter(|a| a.elegido && Clase::de(&a.ruta).is_some())
        .take(2)
        .count();
    let varios_que_ver = que_ver > 1;
    // Mientras quede alguno, cada uno dice cuánto lleva. Acabada, sobra.
    let con_avance = elegibles && archivos.iter().any(|a| a.elegido && a.bajado < a.tamano);
    // Lo que mide la lista por dentro.
    let cabe = if l.compacto {
        l.ancho - 2.0 * (margen(l) + bloques::DENTRO + 1.0)
    } else {
        s.ancho_detalle - 50.0 - 2.0 * bloques::DENTRO
    };
    // Con muchos se busca uno por su nombre: cada uno en su renglón, y su carpeta, una vez, encima de los suyos. Si así no
    // se leería ni «Capítulo 01.mkv», van como cuando son pocos.
    let en_un_renglon = con_filtro && cabe_en_un_renglon(l, con_casilla, cabe);
    let mostrados = visibles.len().min(MAX_ARCHIVOS);
    if visibles.len() > MUCHOS {
        // Con muchos archivos, montamos solo la ventana visible para no construir miles de nodos.
        let pos_por_indice: Vec<usize> = visibles
            .iter()
            .take(mostrados)
            .filter_map(|a| archivos.iter().position(|x| x.indice == a.indice))
            .collect();
        let lineas = std::rc::Rc::new(en_lineas(archivos, pos_por_indice, en_un_renglon));
        let claves = std::rc::Rc::clone(&lineas);
        let lienzo = l.clone();
        let total_archivos = archivos.len();
        let alto = l.k.text_size(if en_un_renglon { RENGLON } else { EN_DOS });
        lista = lista.child(
            col()
                .w_full()
                .growth(rune::GrowthSpec::default())
                .virtual_rows(
                    lineas.len(),
                    alto,
                    move |s: &State, i| {
                        let de = match &claves[i] {
                            Linea::Carpeta(_) => return format!("carpeta-{i}").into(),
                            Linea::Archivo(de) => *de,
                        };
                        let id = s
                            .detalle
                            .as_ref()
                            .and_then(|r| r.as_ref().ok())
                            .and_then(|d| d.archivos.get(de))
                            .map_or(i, |a| a.indice);
                        std::borrow::Cow::Owned(format!("archivo-{id}"))
                    },
                    move |s: &State, i| {
                        let de = match &lineas[i] {
                            Linea::Carpeta(suya) => return fila_carpeta(&lienzo, suya),
                            Linea::Archivo(de) => *de,
                        };
                        let Some(Ok(d)) = s.detalle.as_ref() else {
                            return el();
                        };
                        let Some(a) = d.archivos.get(de) else {
                            return el();
                        };
                        fila_archivo(
                            &lienzo,
                            con_casilla,
                            (a, d.al_final.contains(&a.indice)),
                            elegibles,
                            motor,
                            total_archivos,
                            varios_que_ver,
                            con_avance,
                            en_un_renglon,
                            cabe,
                        )
                    },
                ),
        );
    } else {
        let posiciones: Vec<usize> = visibles
            .iter()
            .filter_map(|a| archivos.iter().position(|x| x.indice == a.indice))
            .collect();
        let lineas = en_lineas(archivos, posiciones, en_un_renglon);
        for (i, linea) in lineas.iter().enumerate() {
            lista = lista.child(match linea {
                Linea::Carpeta(suya) => fila_carpeta(l, suya).key(format!("carpeta-{i}")),
                Linea::Archivo(de) => fila_archivo(
                    l,
                    con_casilla,
                    (&archivos[*de], al_final.contains(&archivos[*de].indice)),
                    elegibles,
                    motor,
                    archivos.len(),
                    varios_que_ver,
                    con_avance,
                    en_un_renglon,
                    cabe,
                ),
            });
        }
    }
    if visibles.is_empty() {
        lista = lista.child(dato(l, t!("Ningún archivo se llama así")));
    } else if visibles.len() > MAX_ARCHIVOS {
        lista = lista.child(dato(
            l,
            tf!(
                "y {} más; escribe parte del nombre para llegar a ellos",
                formato::cantidad((visibles.len() - MAX_ARCHIVOS) as u64)
            ),
        ));
    }
    con_boton(l, encabezado, nombrar, lista).key("bloque-archivos")
}

/// Lo que mide cada renglón de una lista larga.
const RENGLON: f32 = 36.0;
/// Y cada archivo, si lo que ocupa va debajo de su nombre.
const EN_DOS: f32 = 72.0;

/// Lo que ocupa la casilla de cada archivo, con su hueco.
fn mide_la_casilla(l: &Lienzo, con_casilla: bool) -> f32 {
    if con_casilla {
        l.k.text_size(20.0) + 10.0
    } else {
        0.0
    }
}

/// ¿Cabe un nombre corriente con lo que ocupa y sus dos botones al lado? Con la letra grande y la ficha estrecha, no.
fn cabe_en_un_renglon(l: &Lienzo, con_casilla: bool, cabe: f32) -> bool {
    // Doce cifras miden lo que «Capítulo 01.mkv»: tiene más letras, pero estrechas.
    let mide = |letras: usize| descargas::mide(&"0".repeat(letras), l.k.ty.text_small);
    let botones = 2.0 * (l.k.text_size(DIANA) + 2.0);
    mide_la_casilla(l, con_casilla) + mide(12) + 14.0 + mide(6) + botones <= cabe
}

/// Los que se enseñan, con su carpeta encima de los suyos si no la lleva cada uno debajo.
fn en_lineas(archivos: &[Archivo], puestos: Vec<usize>, en_un_renglon: bool) -> Vec<Linea> {
    if en_un_renglon {
        por_carpetas(archivos, &puestos)
    } else {
        puestos.into_iter().map(Linea::Archivo).collect()
    }
}

/// Un renglón de la lista de archivos.
#[derive(Debug, PartialEq, Eq)]
enum Linea {
    Carpeta(String),
    /// Qué puesto tiene en la descarga.
    Archivo(usize),
}

/// Los de esos puestos, cada carpeta una vez encima de los suyos. Si todos están en la misma, sobra decirla.
fn por_carpetas(archivos: &[Archivo], puestos: &[usize]) -> Vec<Linea> {
    let suya = |a: &Archivo| {
        a.ruta
            .parent()
            .map(|c| al_derecho(&c.to_string_lossy()))
            .unwrap_or_default()
    };
    let primera = archivos.first().map(suya);
    let varias = archivos.iter().any(|a| Some(suya(a)) != primera);
    let mut lineas = Vec::with_capacity(puestos.len());
    let mut va = None;
    for &puesto in puestos {
        let Some(a) = archivos.get(puesto) else {
            continue;
        };
        let esta = suya(a);
        if varias && va.as_ref() != Some(&esta) {
            if !esta.is_empty() {
                lineas.push(Linea::Carpeta(esta.clone()));
            }
            va = Some(esta);
        }
        lineas.push(Linea::Archivo(puesto));
    }
    lineas
}

fn fila_carpeta(l: &Lienzo, nombre: &str) -> El {
    row()
        .w_full()
        .h(l.k.text_size(RENGLON))
        .items_end()
        .pb(4.0)
        .child(grupo(l, nombre).truncate_middle().min_w(0.0).grow(1.0))
}

#[expect(
    clippy::too_many_arguments,
    reason = "lo que cambia de una fila a otra y de una lista a otra"
)]
fn fila_archivo(
    l: &Lienzo,
    con_casilla: bool,
    (a, al_final): (&Archivo, bool),
    elegibles: bool,
    motor: EngineKind,
    total_archivos: usize,
    varios_que_ver: bool,
    con_avance: bool,
    en_un_renglon: bool,
    cabe: f32,
) -> El {
    let nombre = al_derecho(&a.ruta.to_string_lossy());
    let parte = if a.tamano == 0 {
        1.0
    } else {
        (a.bajado as f64 / a.tamano as f64) as f32
    };
    let mut fila = row()
        .key(format!("archivo-{}", a.indice))
        .role("listitem")
        .w_full()
        .gap(10.0)
        .items_center();
    let en_cola = total_archivos > 1 && a.elegido && parte < 1.0 && motor == EngineKind::Rqbit;
    if en_cola || a.recuperable.is_some() {
        fila = fila.on_secondary_press(menus::al_pulsar(Sobre::DeDentro(a.indice)));
    }
    fila = if en_un_renglon {
        fila.h(l.k.text_size(RENGLON))
    } else {
        fila.py(8.0)
    };
    if con_casilla {
        let indice = a.indice;
        fila = fila.child(
            Checkbox::new(a.elegido)
                .label(crate::idioma::dicho(nombre.clone()))
                .label_with(|_, _| el())
                .on_toggle(move |s: &mut State| runtime::alternar_archivo(s, indice))
                .build(&l.k)
                .min_h(DIANA),
        );
    }
    let tinta = if a.elegido {
        l.tk.tinta[0]
    } else {
        l.tk.tinta[2]
    };
    // Lo que lo distingue es su nombre y cómo acaba: va solo en su renglón, y debajo lo demás.
    let solo = al_derecho(&a.ruta.file_name().unwrap_or_default().to_string_lossy());
    let mut textos = col().grow(1.0).min_w(0.0).gap(2.0).child(
        text(solo.clone())
            .font(l.k.ty.text_small)
            .color(tinta)
            .truncate_middle()
            .help_when_truncated(nombre),
    );
    // Hacia abajo: «100 %» solo cuando está entero.
    let lleva = (parte.clamp(0.0, 1.0) * 100.0).floor();
    let con_avance = con_avance && a.elegido;
    if con_avance {
        textos = textos.child(
            row()
                .w_full()
                .h(l.k.text_size(14.0))
                .gap(8.0)
                .items_center()
                .child(
                    Progress::new(Some(parte.clamp(0.0, 1.0)))
                        .height(3.0)
                        .color(l.tk.accent)
                        // Al principio solo se ve el carril: con la tinta del avance de arriba.
                        .track_color(l.tk.fill[2])
                        .build(&l.k)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    // La raya sola no dice si va por el 0 o por el 5: escrito, y todos en su columna.
                    row()
                        .w(l.k.text_size(38.0))
                        .shrink_by(0.0)
                        .justify_end()
                        .child(
                            dato(l, tf!("{} %", lleva))
                                .font(l.k.ty.text_xsmall)
                                .font_features([(*b"tnum", 1)])
                                .key(format!("lleva-{}", a.indice)),
                        ),
                ),
        );
    }
    let carpeta = a
        .ruta
        .parent()
        .map(|c| al_derecho(&c.to_string_lossy()))
        .filter(|c| !c.is_empty());
    let pesa = formato::tamano(a.tamano);
    // Cuánto lleva el que va a medias, si cabe: lo que no se puede perder es el nombre, ni la carpeta.
    let mide = Some(lleva)
        .filter(|lleva| a.elegido && !con_avance && (1.0..100.0).contains(lleva))
        .map(|lleva| format!("{} · {pesa}", tf!("{} %", lleva)))
        .filter(|dicho| {
            let mide = |t: &str| descargas::mide(t, l.k.ty.text_small);
            let casilla = mide_la_casilla(l, con_casilla);
            let botones = 3.0 * (l.k.text_size(DIANA) + 2.0);
            let al_lado = match (&carpeta, en_un_renglon) {
                (_, true) => mide(&solo) + 14.0,
                (Some(c), false) => mide(&format!(" · {c}")),
                (None, false) => 0.0,
            };
            casilla + al_lado + mide(dicho) + botones <= cabe
        })
        .unwrap_or(pesa);
    let mide = dato(l, mide).font_features([(*b"tnum", 1)]);
    let mut debajo = row().min_h(l.k.text_size(24.0)).gap(2.0).items_center();
    debajo = if en_un_renglon {
        debajo.shrink_by(0.0).child(mide.pr(4.0))
    } else {
        debajo.w_full().child(
            row()
                .grow(1.0)
                .min_w(0.0)
                // Si no cabe todo, cede la carpeta.
                .child(mide.shrink_by(0.0))
                .children(carpeta.map(|c| dato(l, format!(" · {c}")).truncate_middle())),
        )
    };
    // Solo un torrent trae varios, y ese se ve mientras baja.
    let se_puede = a.elegido && (motor == EngineKind::Rqbit || parte >= 1.0);
    let se_ofrece = se_puede && varios_que_ver;
    // Al señalarlo dice qué hace, y a quien lo oye, además, con cuál.
    let boton = |icono: &'static rune::Icon, corto: &str, entero: String| {
        IconButton::new(icono)
            .control_size(ControlSize::Small)
            .dice_corto(corto, entero)
    };
    if let Some(invitacion) = crate::reproduccion::invitacion(&a.ruta).filter(|_| se_ofrece) {
        let indice = a.indice;
        debajo = debajo.child(
            boton(&icons::SEGUIR, invitacion, format!("{invitacion}: {solo}"))
                .variant(IconButtonVariant::GhostMuted)
                .on_press(move |s: &mut State| crate::reproduccion::ver(s, indice))
                .build(&l.k)
                .key(format!("ver-{indice}")),
        );
    } else if en_un_renglon && elegibles && varios_que_ver {
        debajo = debajo.child(el().w(DIANA));
    }
    if en_cola {
        let indice = a.indice;
        let (icono, nombre, variante) = if al_final {
            (
                &icons::ULTIMO,
                t!("Se deja para el final; pulsa para quitarlo"),
                IconButtonVariant::Neutral,
            )
        } else if a.prioritario {
            (
                &icons::PRIMERO,
                t!("Se descarga primero; pulsa para quitarlo"),
                IconButtonVariant::Neutral,
            )
        } else {
            (
                &icons::PRIMERO,
                t!("Descargar primero"),
                IconButtonVariant::GhostMuted,
            )
        };
        debajo = debajo.child(
            boton(icono, nombre, format!("{nombre}: {solo}"))
                .variant(variante)
                .on_press(move |s: &mut State| {
                    if al_final {
                        runtime::dejar_al_final(s, indice, false);
                    } else {
                        runtime::priorizar(s, indice);
                    }
                })
                .build(&l.k)
                .mx(SOBRA)
                .my(SOBRA)
                .key(format!("primero-{indice}")),
        );
    } else if en_un_renglon && elegibles && motor == EngineKind::Rqbit {
        // Lo que mide cada uno, en su columna, tenga los botones que tenga.
        debajo = debajo.child(el().w(DIANA + 2.0 * SOBRA));
    }
    if a.recuperable.is_some() {
        let indice = a.indice;
        debajo = debajo.child(
            boton(
                &icons::PAPELERA,
                t!("Mandar a la Papelera"),
                tf!(
                    "Mandar a la Papelera solo este archivo: {}",
                    a.ruta.to_string_lossy()
                ),
            )
            .variant(IconButtonVariant::GhostMuted)
            .on_press(move |s: &mut State| {
                crate::torrents::preguntar_quitar_archivo(s, indice);
            })
            .build(&l.k)
            .key(format!("papelera-{indice}")),
        );
    }
    if en_un_renglon {
        fila.child(textos).child(debajo)
    } else {
        fila.child(textos.child(debajo))
    }
}

/// Los que llevan lo escrito tal cual; si no hay ninguno, los que llevan todas las palabras. Así
/// «temporada 2» no trae el capítulo 2 de la primera.
fn que_coinciden<'a>(archivos: &'a [Archivo], buscado: &str) -> Vec<&'a Archivo> {
    if buscado.is_empty() {
        return archivos.iter().collect();
    }
    let palabras: Vec<&str> = buscado.split_whitespace().collect();
    let mut exactos = Vec::new();
    let mut por_palabras = Vec::new();
    for a in archivos {
        let ruta = formato::llano(&a.ruta.to_string_lossy());
        if ruta.contains(buscado) {
            exactos.push(a);
        } else if exactos.is_empty() && palabras.iter().all(|p| ruta.contains(p)) {
            por_palabras.push(a);
        }
    }
    if exactos.is_empty() {
        por_palabras
    } else {
        exactos
    }
}

/// Encontrar unos archivos entre muchos y elegirlos o descartarlos de una vez.
fn filtro(s: &State, l: &Lienzo, visibles: &[&Archivo], elegibles: bool, filtrado: bool) -> El {
    let indices: Vec<usize> = visibles.iter().map(|a| a.indice).collect();
    let todos = visibles.iter().all(|a| a.elegido);
    let mut caja = col().w_full().pt(4.0).pb(8.0).gap(8.0).child(
        TextInput::new(&s.filtro_archivos)
            .label(t!("Filtrar los archivos"))
            .placeholder(super::piezas::ayuda(t!("Filtrar: temporada 2, srt…")))
            .width(None)
            .on_edit(|s: &mut State| &mut s.filtro_archivos)
            .build(&l.k)
            .key("filtro-archivos"),
    );
    if elegibles && !indices.is_empty() {
        let cuantos = formato::cantidad(indices.len() as u64);
        let nombre = match (filtrado, todos) {
            (true, false) => tf!("Marcar estos {cuantos}"),
            (true, true) => tf!("Desmarcar estos {cuantos}"),
            (false, false) => t!("Descargar todos").to_owned(),
            // Sin filtro, quitarlos todos no dejaría nada que bajar.
            (false, true) => return caja,
        };
        let pendientes: Vec<usize> = visibles
            .iter()
            .filter(|a| a.elegido && a.bajado < a.tamano)
            .map(|a| a.indice)
            .collect();
        let delante = visibles
            .iter()
            .filter(|a| pendientes.contains(&a.indice))
            .all(|a| a.prioritario);
        let primero = (filtrado && !pendientes.is_empty()).then(|| {
            Button::new(crate::idioma::dicho(if delante {
                t!("Devolver a su turno")
            } else {
                t!("Descargar primero")
            }))
            .variant(ButtonVariant::Ghost)
            .control_size(rune_kit::ControlSize::Small)
            .on_press(move |s: &mut State| runtime::priorizar_varios(s, &pendientes, !delante))
            .build(&l.k)
            .key("priorizar-filtrados")
        });
        // Su palabra empieza donde el campo. Si ni así caben los dos, el segundo va debajo.
        let primero = primero.map(|b| a_su_columna(b, Lado::Izquierdo));
        caja = caja.child(
            row().w_full().flex_wrap().gap(8.0).children(primero).child(
                Button::new(crate::idioma::dicho(nombre))
                    .control_size(rune_kit::ControlSize::Small)
                    .on_press(move |s: &mut State| runtime::elegir_varios(s, &indices, !todos))
                    .build(&l.k)
                    .key("elegir-filtrados"),
            ),
        );
    }
    caja
}

/// Qué partes han llegado, y cuáles no tiene ahora nadie de los conectados.
fn tira(l: &Lienzo, tramos: &[Tramo]) -> El {
    let nadie = tramos
        .iter()
        .filter(|t| t.hay < 1.0 && t.tienen == Some(0))
        .count();
    let enteros = tramos.iter().filter(|t| t.hay >= 1.0).count();
    let dicho = match (nadie * 100).div_ceil(tramos.len()) {
        0 => tf!(
            "{} de cada 100 partes enteras",
            enteros * 100 / tramos.len()
        ),
        n => tf!("Nadie de los conectados tiene {n} de cada 100 partes"),
    };
    col()
        .key("tira")
        .w_full()
        .gap(6.0)
        .child(grupo(l, t!("Partes")))
        .child(
            row()
                .w_full()
                .h(14.0)
                .clip_rounded(3.0)
                .role("img")
                .label(crate::idioma::dicho(dicho.clone()))
                .fill(l.tk.fill[1])
                .children(tramos.iter().enumerate().map(|(i, t)| {
                    let falta = t.hay < 1.0 && t.tienen == Some(0);
                    el().key(format!("tramo-{i}"))
                        .grow(1.0)
                        .h_full()
                        .fill(if falta {
                            l.tk.warn.alpha(0.55)
                        } else {
                            l.tk.accent.alpha(t.hay.clamp(0.0, 1.0))
                        })
                })),
        )
        .child(dato(l, dicho).max_lines(0))
}

fn pares(l: &Lienzo, f: &Fila, pares: &[Par]) -> El {
    let mut lista = col()
        .w_full()
        .gap(2.0)
        .child(grupo(l, t!("Conectados ahora")));
    for (i, p) in pares.iter().take(MAX_PARES).enumerate() {
        let flujo = [
            (
                [p.bajada, p.bajado],
                &icons::BAJANDO,
                [t!("bajando a"), t!("descargado en total:")],
            ),
            (
                [p.subida, p.subido],
                &icons::COMPARTIENDO,
                [t!("subiendo a"), t!("subido en total:")],
            ),
        ]
        .into_iter()
        .filter_map(|(cifras, icono, [a, total])| {
            // La unidad dice cuál es cada una: «1,2 MB/s · 340 MB».
            let [va, lleva] = cifras.map(|c| c.filter(|c| *c > 0));
            let (va, lleva) = (va.map(formato::velocidad), lleva.map(formato::tamano));
            let juntas = |cifras: [Option<String>; 2], entre| {
                let hay: Vec<String> = cifras.into_iter().flatten().collect();
                (!hay.is_empty()).then(|| hay.join(entre))
            };
            let dicho = juntas(
                [
                    va.as_ref().map(|v| format!("{a} {v}")),
                    lleva.as_ref().map(|v| format!("{total} {v}")),
                ],
                ", ",
            )?;
            Some(
                row()
                    .gap(4.0)
                    .items_center()
                    .role("img")
                    .label(crate::idioma::dicho(dicho))
                    .child(icon(icono, 14.0).color(l.tk.tinta[2]))
                    .child(dato(l, juntas([va, lleva], " · ")?).font_features([(*b"tnum", 1)])),
            )
        });
        let programa = p.cliente.as_deref().map(al_derecho);
        let lleva = p.progreso.map(|p| tf!("{:.0} %", p * 100.0));
        let pais =
            undaload_engines::pais::de_direccion(&p.direccion).map(|nombre| tf!("País: {nombre}"));
        let quien: Vec<String> = programa.into_iter().chain(lleva).chain(pais).collect();
        // De eD2k quien decide con quién habla es aMule.
        let vetar = (f.motor == EngineKind::Rqbit).then(|| {
            let direccion = p.direccion.clone();
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::GhostMuted)
                .dice(tf!("No hablar con {direccion}"))
                .on_press(move |s: &mut State| a_fondo::no_hablar(s, &direccion))
                .build(&l.k)
                .key(format!("no-hablar-{i}"))
        });
        lista = lista.child(
            row()
                .key(format!("par-{i}"))
                .w_full()
                .py(5.0)
                .gap(8.0)
                .items_center()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(dato(l, p.direccion.clone()).color(l.tk.tinta[1]))
                        .children((!quien.is_empty()).then(|| dato(l, quien.join(" · "))))
                        // Ninguno de los dos tenía el puerto abierto. Aparte: con lo demás se cortaba.
                        .children(
                            p.presentado
                                .then(|| dato(l, t!("Te lo ha presentado otra persona"))),
                        )
                        // Debajo: al lado, en la ficha estrecha se cortaba quién es.
                        .child(
                            row()
                                .w_full()
                                .gap(10.0)
                                .flex_wrap()
                                .items_center()
                                .children(flujo),
                        ),
                )
                .children(vetar),
        );
    }
    lista
}

fn rastreadores(s: &State, l: &Lienzo, f: &Fila, d: &Detalle) -> El {
    const A_LA_VISTA: usize = 12;
    let lista = &d.rastreadores;
    let quieto = s.cambiando.contains_key(&f.id);
    let en_marcha = lista.iter().any(|r| r.estado != EstadoRastreador::EnPausa);
    // A uno privado, sin el suyo no llega nadie.
    let se_quitan = !d.privado || lista.len() > 1;
    let otra_vez = f.id.clone();
    let ahora = SystemTime::now();
    let titulo = if lista.len() == 1 {
        t!("Rastreador")
    } else {
        t!("Rastreadores")
    };
    let mut columna = col()
        .w_full()
        .gap(8.0)
        .role("list")
        .label(titulo)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(grupo(l, titulo).grow(1.0).min_w(0.0))
                .children(en_marcha.then(|| {
                    Button::new(t!("Preguntar otra vez"))
                        .variant(ButtonVariant::Ghost)
                        .control_size(rune_kit::ControlSize::Small)
                        .disabled(quieto)
                        .on_press(move |s: &mut State| a_fondo::preguntar(s, &otra_vez))
                        .build(&l.k)
                        .key("preguntar-otra-vez")
                })),
        )
        .children(lista.iter().take(A_LA_VISTA).enumerate().map(|(i, r)| {
            let color = match r.estado {
                EstadoRastreador::Responde => l.tk.ok,
                EstadoRastreador::Falla(_) => l.tk.warn,
                _ => l.tk.tinta[2],
            };
            let (id, servidor) = (f.id.clone(), r.servidor.clone());
            let quitar = se_quitan.then(|| {
                IconButton::new(&icons::QUITAR)
                    .variant(IconButtonVariant::GhostMuted)
                    .dice_corto(t!("Quitar"), tf!("Quitar {servidor}"))
                    .disabled(quieto)
                    .on_press(move |s: &mut State| {
                        a_fondo::quitar_rastreador(s, &id, servidor.clone());
                    })
                    .build(&l.k)
                    .key(format!("quitar-rastreador-{i}"))
            });
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .role("listitem")
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(dato(l, r.servidor.clone()))
                        .child(dato(l, como_va(r, ahora)).color(color).max_lines(0)),
                )
                .children(quitar)
        }));
    if let Some(resto) = lista.len().checked_sub(A_LA_VISTA).filter(|n| *n > 0) {
        columna = columna.child(dato(l, tf!("Y {resto} más")));
    }
    columna
}

/// Lo último que se sabe de un rastreador, en una línea.
fn como_va(r: &Rastreador, ahora: SystemTime) -> String {
    let que = match r.estado {
        EstadoRastreador::Responde => t!("Responde").to_owned(),
        EstadoRastreador::Falla(fallo) => match fallo {
            FalloRastreador::Tarda => t!("Falla: no contesta a tiempo").to_owned(),
            FalloRastreador::NoExiste => t!("Falla: no se encuentra el servidor").to_owned(),
            FalloRastreador::Rechaza => t!("Falla: rechaza este torrent").to_owned(),
            FalloRastreador::Http(codigo) => tf!("Falla: responde con un error {codigo}"),
            FalloRastreador::SinI2p => t!("Es de I2P: enciéndelo en Ajustes").to_owned(),
            FalloRastreador::EntrandoEnI2p => t!("Entrando en I2P").to_owned(),
            FalloRastreador::NoSePuede => t!("Falla: no se puede hablar con él").to_owned(),
        },
        EstadoRastreador::Esperando => t!("Esperando respuesta").to_owned(),
        EstadoRastreador::EnPausa => return t!("En pausa: no se le pregunta").to_owned(),
        EstadoRastreador::NoAdmitido => {
            return t!("No se usa: solo sirve a navegadores").to_owned();
        }
    };
    match r
        .ultimo_intento
        .and_then(|hora| ahora.duration_since(hora).ok())
        .map(|hace| hace.as_secs())
    {
        Some(0..60) => tf!("{que} · hace un momento"),
        Some(segundos) => tf!("{que} · hace {}", formato::duracion(segundos)),
        None => que,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_carpeta_se_dice_una_vez_y_solo_si_hay_varias() {
        let archivo = |indice, ruta: &str| Archivo {
            indice,
            ruta: ruta.into(),
            tamano: 1,
            bajado: 0,
            elegido: true,
            prioritario: false,
            recuperable: None,
        };
        let dos = [
            archivo(0, "T1/a.mkv"),
            archivo(1, "T1/b.mkv"),
            archivo(2, "T2/a.mkv"),
            archivo(3, "leeme.txt"),
        ];
        let carpeta = |c: &str| Linea::Carpeta(c.to_owned());
        assert_eq!(
            por_carpetas(&dos, &[0, 1, 2, 3]),
            [
                carpeta("T1"),
                Linea::Archivo(0),
                Linea::Archivo(1),
                carpeta("T2"),
                Linea::Archivo(2),
                Linea::Archivo(3),
            ]
        );
        // Filtrada a una de las dos, hace falta saber cuál.
        assert_eq!(por_carpetas(&dos, &[2]), [carpeta("T2"), Linea::Archivo(2)]);
        assert_eq!(por_carpetas(&dos[..2], &[0, 1]).len(), 2, "sobra decirla");
    }

    #[test]
    fn el_filtro_prefiere_lo_escrito_tal_cual() {
        let archivos: Vec<Archivo> = [
            "Temporada 1/Capítulo 02.mkv",
            "Temporada 2/Capítulo 01.mkv",
            "Temporada 2/Capítulo 01.srt",
        ]
        .iter()
        .enumerate()
        .map(|(indice, ruta)| Archivo {
            indice,
            ruta: ruta.into(),
            tamano: 1,
            prioritario: false,
            recuperable: None,
            bajado: 0,
            elegido: true,
        })
        .collect();
        let indices = |t: &str| -> Vec<usize> {
            que_coinciden(&archivos, t)
                .iter()
                .map(|a| a.indice)
                .collect()
        };
        assert_eq!(indices("temporada 2"), [1, 2]);
        assert_eq!(indices("2 srt"), [2]);
        assert_eq!(indices("capitulo"), [0, 1, 2]);
        assert!(indices("nada").is_empty());
    }

    #[test]
    fn de_una_de_ed2k_se_dice_si_se_comparte_y_quien_la_pide() {
        let dice = |pedida, enviando, esperan| {
            en_ed2k(EnEd2k::Compartida {
                pedida,
                enviando,
                esperan,
            })
        };
        assert_eq!(dice(0, 0, 0), "La compartes; nadie la ha pedido todavía");
        assert_eq!(dice(1, 0, 0), "La compartes: pedida 1 vez");
        assert_eq!(
            dice(37, 1, 5),
            "La compartes: pedida 37 veces, 1 descargándola ahora, 5 esperando"
        );
        for no in [
            EnEd2k::SinRed,
            EnEd2k::Volviendo,
            EnEd2k::NoLaRecoge,
            EnEd2k::Fuera,
        ] {
            assert!(en_ed2k(no).starts_with("No se comparte: "));
        }
    }

    #[test]
    fn de_ed2k_se_cuentan_fuentes_y_no_conexiones() {
        use undaload_engines::amule::DeEd2k;
        let mut s = State::default();
        crate::escenas::ESCENAS
            .iter()
            .find(|(n, _)| *n == "ed2k-descargas")
            .expect("escena")
            .1(&mut s);
        let mut f = s.fila_por_id("e1").expect("fila");
        assert_eq!(quienes(&s, &f, 312), ("Fuentes", "312".to_owned()));
        let dice = DeEd2k {
            fase: None,
            enviando: Some(8),
        };
        s.ed2k.insert("e1".into(), dice);
        assert_eq!(quienes(&s, &f, 312).1, "312 · 8 enviando");
        f.motor = EngineKind::Rqbit;
        assert_eq!(quienes(&s, &f, 312), ("Conectados", "312".to_owned()));
    }
}
