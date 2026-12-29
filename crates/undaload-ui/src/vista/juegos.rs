//! Juegos: la tarjeta con su portada, el escaparate de antes de buscar y el botón «Jugar».

use crate::idioma::text;
use rune::{El, LiveRegion, col, el, row};
use rune_kit::{Button, Skeleton};
use undaload_sources::juego::{Encaje, Juego, Permiso};
use undaload_sources::programa::Sistema;

use super::Lienzo;
use super::buscar::abrir_web;
use super::marea::{Mar, bajo_el_mensaje, olita};
use super::piezas::{ancho_panel, avance_largo, dato, estado, margen, principal};
use super::vistazo::portada_sin_nombre as portada;
use crate::consultor;
use crate::formato;
use crate::icons;
use crate::juegos::{self, Estante};
use crate::jugar::{self, Freno};
use crate::obra;
use crate::state::{Pantalla, Resultado, State};
use crate::vista::piezas::Dice as _;

/// Lo menos que mide una tarjeta para que quepan dos en un iPhone puesto de pie.
const TARJETA: f32 = 212.0;
const HUECO: f32 = 16.0;
/// Lo más ancho que llega a ser el escaparate.
const ESCAPARATE: f32 = 1_080.0;

/// Lo mismo que [`Encaje::frase`], suelto: sin una etiqueta delante hay que decir qué no consta.
fn dicho(e: Encaje) -> &'static str {
    match e {
        Encaje::NoConsta => t!("No consta si es para Mac"),
        otro => otro.frase(),
    }
}

/// Una explicación, en las líneas que necesite. No parte de [`dato`], que es de una sola línea: a algún
/// ancho Rune la seguía cortando aunque se le pidiera pasar a la siguiente.
pub(super) fn parrafo(l: &Lienzo, texto: &str) -> El {
    text(formato::juntas(texto))
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[2])
        .wrap()
}

/// ¿Funcionará aquí? Con icono y palabra: el color no lo dice solo.
fn encaje(l: &Lienzo, e: Encaje) -> El {
    match e {
        Encaje::Funciona => estado(l, &icons::HECHO, e.frase(), l.tk.ok),
        // Sin la marca de comprobado: no lo ha comprobado nadie.
        Encaje::SegunSuAutor | Encaje::NoConsta => dato(l, dicho(e)),
        // Que falte aún no es que algo vaya mal.
        Encaje::TodaviaNo => dato(l, dicho(e)),
        Encaje::No => estado(l, &icons::ALERTA, e.frase(), l.tk.warn),
    }
}

/// Si va aquí, para su fila. Lo que calla la fuente lo puede decir el nombre del archivo.
fn en_una_linea(r: &Resultado, e: Encaje) -> String {
    match (e, crate::aqui::va_aqui(r), crate::aqui::sistemas(r).first()) {
        (Encaje::NoConsta, Some(true), _) => t!("Para Mac").to_owned(),
        (Encaje::NoConsta | Encaje::No, Some(false), Some(Sistema::Maquina(cual))) => {
            tf!("De {cual}: aquí, con un emulador")
        }
        (Encaje::NoConsta | Encaje::No, Some(false), Some(sistema)) => {
            tf!("Para {}", sistema.nombre())
        }
        _ => dicho(e).to_owned(),
    }
}

/// Lo primero que se dice de un juego en su fila.
pub(super) fn segunda_linea(r: &Resultado) -> Vec<String> {
    let Some(j) = &r.juego else {
        return vec![en_una_linea(r, Encaje::NoConsta)];
    };
    let mut partes = vec![en_una_linea(r, j.encaje)];
    if let Some(regalo) = &j.regalo {
        partes.push(tf!(
            "{}, en {}",
            juegos::cuando_acaba(regalo.hasta, consultor::ahora()),
            regalo.tienda
        ));
    }
    if j.permiso == Permiso::SinComprobar {
        partes.push(t!("Permiso sin comprobar").to_owned());
    }
    partes.extend(j.genero.clone());
    partes.extend(j.idioma.as_deref().map(juegos::idiomas_dichos));
    partes
}

/// Lo que se hace con un juego desde su ficha, si no es lo de cualquier otro resultado.
pub(super) fn botones(s: &State, l: &Lienzo, r: &Resultado) -> Option<El> {
    let j = r.juego.as_ref()?;
    if r.partida().is_some() {
        return Some(de_jugar(s, l, r));
    }
    let web = r.web().filter(|_| !r.descargable())?.to_owned();
    let (nombre, explicacion) = if let Some(regalo) = &j.regalo {
        if regalo.hasta <= consultor::ahora() {
            return Some(dato(l, t!("Este regalo ya se ha acabado")));
        }
        (
            t!("Ver en la tienda"),
            tf!(
                "Te lo quedas en {}, con tu cuenta de allí. Undaload no te la pide.",
                regalo.tienda
            ),
        )
    } else if j.permiso == Permiso::SinComprobar {
        (
            t!("Abrir su página"),
            t!("Permiso sin comprobar: nadie ha dejado dicho que se pueda repartir, así que desde aquí no \
             se descarga.")
                .to_owned(),
        )
    } else {
        (
            t!("Abrir la página de su autor"),
            t!("Se descarga allí. Lo de que es para Mac lo dice quien lo ha hecho.").to_owned(),
        )
    };
    Some(
        col()
            .w_full()
            .gap(8.0)
            .child(
                Button::new(crate::idioma::dicho(nombre))
                    .icon(&icons::ABRIR)
                    .control_size(rune_kit::ControlSize::Large)
                    .skin(principal(&l.k, &l.tk))
                    .on_press(abrir_web(web))
                    .build(&l.k)
                    .key("abrir-web")
                    .w_full(),
            )
            // Lo que tiene prisa, junto al botón y no solo en sus datos.
            .children(j.regalo.as_ref().map(|regalo| {
                text(juegos::cuando_acaba(regalo.hasta, consultor::ahora()))
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[0])
                    .key("hasta-cuando")
            }))
            .child(parrafo(l, &explicacion)),
    )
}

/// «Jugar» y, mientras se prepara, por dónde va.
fn de_jugar(s: &State, l: &Lienzo, r: &Resultado) -> El {
    let pila = col().w_full().gap(8.0);
    if let Some(marcha) = jugar::marcha(s, r) {
        return pila.child(avance(s, l, &marcha)).child(
            Button::new(t!("Ver en Descargas"))
                .on_press(|s: &mut State| s.ir_a(Pantalla::Descargas))
                .build(&l.k)
                .key("ver-descargas"),
        );
    }
    if let Some(freno) = jugar::freno(s, r) {
        return con_freno(s, l, r, &freno);
    }
    let destino = r.clone();
    let pila = pila.child(
        Button::new(t!("Jugar"))
            .icon(&icons::SEGUIR)
            .control_size(rune_kit::ControlSize::Large)
            .skin(principal(&l.k, &l.tk))
            .on_press(move |s: &mut State| jugar::jugar(s, &destino))
            .build(&l.k)
            .key("jugar")
            .w_full(),
    );
    match jugar::fallo(s, r) {
        Some(motivo) => pila.child(queja(l, motivo)),
        None => pila.child(parrafo(
            l,
            &tf!(
                "Se descarga, se analiza y se abre solo. La primera vez se instala también ScummVM, el \
                 programa gratuito que lo hace funcionar, de scummvm.org: unos {}.",
                formato::tamano(undaload_engines::partidas::BYTES)
            ),
        )),
    }
}

fn queja(l: &Lienzo, motivo: String) -> El {
    row()
        .w_full()
        .gap(8.0)
        .items_start()
        .child(rune::icon(&icons::ALERTA, 16.0).color(l.tk.bad))
        .child(
            text(motivo)
                .font(l.k.ty.ui)
                .color(l.tk.bad)
                .wrap()
                .min_w(0.0)
                .grow(1.0)
                .live_region(LiveRegion::Polite),
        )
}

/// En vez de «Jugar», lo que se puede hacer con algo que no se abre.
fn con_freno(s: &State, l: &Lienzo, r: &Resultado, freno: &Freno) -> El {
    let pila = col().w_full().gap(8.0);
    let Freno::NoLimpia { id, repetir } = freno else {
        return pila.child(avance(s, l, &analizandose()));
    };
    let motivo = s.verificaciones.get(id).map(jugar::no_se_abre);
    let (destino, suya, otra) = (r.clone(), id.clone(), id.clone());
    let primero = if *repetir {
        Button::new(t!("Analizar otra vez"))
            .on_press(move |s: &mut State| jugar::analizar_otra_vez(s, &destino, &suya))
    } else {
        // Con malware, repetirlo no cambia nada: allí se ve lo que se ha apartado.
        Button::new(t!("Ver en Descargas")).on_press(|s: &mut State| s.ir_a(Pantalla::Descargas))
    };
    pila.child(
        row()
            .w_full()
            .gap(8.0)
            .child(
                primero
                    .control_size(rune_kit::ControlSize::Large)
                    .skin(principal(&l.k, &l.tk))
                    .build(&l.k)
                    .key("con-freno")
                    .grow(1.0),
            )
            .child(
                Button::new(t!("Quitar"))
                    .control_size(rune_kit::ControlSize::Large)
                    .on_press(move |s: &mut State| {
                        if let Some(f) = s.fila_por_id(&otra) {
                            let cuadro = crate::entregar::quitar(s, &f);
                            s.abrir(cuadro);
                        }
                    })
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!("Quitar {}", r.hit.title)))
                    .key("quitar-juego"),
            ),
    )
    .children(motivo.map(|m| queja(l, m.to_owned())))
}

fn analizandose() -> jugar::Marcha {
    jugar::Marcha {
        dicho: t!("Comprobando que no traiga nada malo").to_owned(),
        avance: None,
    }
}

/// La frase de lo que se está haciendo y, si se sabe, una barra.
pub(super) fn avance(s: &State, l: &Lienzo, marcha: &jugar::Marcha) -> El {
    let barra = marcha
        .avance
        .map(|parte| avance_largo(s, l, parte, marcha.dicho.clone()));
    col()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .min_h(l.k.text_size(28.0))
                .gap(10.0)
                .items_center()
                .children(barra.is_none().then(|| olita(l)))
                .child(
                    parrafo(l, &marcha.dicho)
                        .min_w(0.0)
                        .grow(1.0)
                        .live_region(LiveRegion::Polite),
                ),
        )
        .children(barra)
}

/// Con algo que enseñar o por llegar, el agua se retira.
pub(super) fn orilla(s: &State, l: &Lienzo) -> Mar {
    let e = &s.escaparate;
    let ahora = consultor::ahora();
    let vigente = |r: &Resultado| r.juego.as_ref().is_some_and(|j| j.vigente(ahora));
    let vacio = |que: &Estante| matches!(que, Some(Ok(lista)) if lista.is_empty());
    let ninguna =
        vacio(&e.jugables) && matches!(&e.regalos, Some(Ok(lista)) if !lista.iter().any(vigente));
    let sin_red = matches!(&e.regalos, Some(Err(_)));
    if sin_red {
        bajo_el_mensaje(l, 120.0).en_bajamar()
    } else if ninguna {
        bajo_el_mensaje(l, 120.0)
    } else {
        Mar::Bajamar
    }
}

/// Lo que se ve en Juegos antes de buscar nada.
pub(super) fn escaparate(s: &State, l: &Lienzo) -> El {
    let e = &s.escaparate;
    let ahora = consultor::ahora();
    // Lo que se acaba con la ventana abierta deja de estar.
    let regalos = e.regalos.as_ref().map(|r| {
        r.as_ref().map_err(String::as_str).map(|lista| {
            lista
                .iter()
                .filter(|r| r.juego.as_ref().is_some_and(|j| j.vigente(ahora)))
                .collect::<Vec<_>>()
        })
    });
    let jugables = de_estante(&e.jugables);
    let nada = sin_nada(&jugables) && sin_nada(&regalos);
    if nada {
        return super::piezas::vacio(
            s,
            l,
            t!("Ahora no hay juegos que enseñar"),
            t!("Busca uno por su nombre. Los regalos cambian cada semana."),
            None,
        );
    }
    // Si no ha contestado nadie, se dice una vez y con un solo botón.
    let falla = regalos.as_ref().and_then(|r| r.as_ref().err());
    if let Some(motivo) = falla {
        let motivo = formato::mayuscula(motivo);
        return super::piezas::sin_respuesta(
            s,
            l,
            t!("No se han podido mirar los juegos"),
            &tf!("{motivo}. Lo que ya tienes sigue en Descargas."),
            Some(
                Button::new(t!("Volver a intentarlo"))
                    .on_press(juegos::mirar)
                    .build(&l.k)
                    .key("repetir-juegos"),
            ),
        );
    }
    let cuerpo = col()
        .key("escaparate")
        .w_full()
        .max_w(ESCAPARATE)
        .gap(32.0)
        .children((!sin_nada(&jugables)).then(|| {
            seccion(
                s,
                l,
                t!("Para jugar ahora mismo"),
                t!("Aventuras que sus autores regalan. Pulsa «Jugar» y Undaload se ocupa de todo."),
                jugables,
                "",
            )
        }));
    cuerpo
        .child(seccion(
            s,
            l,
            t!("En tienda ahora"),
            t!("Juegos completos que las tiendas regalan unos días. Te los quedas con tu cuenta de allí."),
            regalos,
            t!("Ahora mismo no hay ningún regalo. Suelen cambiar cada semana."),
        ))
}

type Vista<'a> = Option<Result<Vec<&'a Resultado>, &'a str>>;

/// Ha contestado, y no hay ninguno.
fn sin_nada(que: &Vista) -> bool {
    matches!(que, Some(Ok(lista)) if lista.is_empty())
}

fn de_estante(e: &Estante) -> Vista<'_> {
    e.as_ref().map(|r| {
        r.as_ref()
            .map_err(String::as_str)
            .map(|lista| juegos::uno_de_cada(lista))
    })
}

fn seccion(s: &State, l: &Lienzo, titulo: &str, explicacion: &str, que: Vista, nada: &str) -> El {
    let (columnas, ancho) = medidas(s, l);
    let rejilla = || row().w_full().flex_wrap().gap(HUECO);
    // Sin nada que enseñar, contar para qué sirve es llenar de texto un hueco.
    let vacia = sin_nada(&que);
    // Dicho en todas no distingue a ninguna.
    let todas_van = matches!(&que, Some(Ok(lista)) if lista.iter().all(|r| {
        r.juego.as_ref().is_some_and(|j| j.encaje == Encaje::Funciona)
    }));
    let contenido = match que {
        None => rejilla()
            .role("status")
            .label(crate::idioma::dicho(tf!("{titulo}: preguntando")))
            .children((0..columnas * 2).map(|i| por_llegar(l, i, ancho))),
        Some(Err(motivo)) => row()
            .w_full()
            .gap(12.0)
            .items_center()
            .flex_wrap()
            .child(estado(
                l,
                &icons::ALERTA,
                tf!("No se ha podido mirar: {}", motivo.to_lowercase()),
                l.tk.warn,
            ))
            .child(
                Button::new(t!("Volver a intentarlo"))
                    .on_press(juegos::mirar)
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!("{titulo}: volver a intentarlo")))
                    .key("repetir-estante"),
            ),
        Some(Ok(lista)) if lista.is_empty() => parrafo(l, nada),
        Some(Ok(lista)) => rejilla()
            .role("list")
            .label(crate::idioma::dicho(titulo))
            .children(
                lista
                    .into_iter()
                    .map(|r| tarjeta(s, l, r, ancho, !todas_van)),
            ),
    };
    col()
        .key(format!("estante-{titulo}"))
        .w_full()
        .gap(if vacia { 2.0 } else { 14.0 })
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(
                    text(titulo)
                        .role("heading")
                        .font(l.k.ty.body_medium)
                        .color(l.tk.tinta[0]),
                )
                .children((!vacia).then(|| parrafo(l, explicacion))),
        )
        .child(contenido)
}

/// Lo que queda para el escaparate: el panel sin sus márgenes ni la ficha, si está abierta.
pub(super) fn sitio(s: &State, l: &Lienzo) -> f32 {
    let ficha = if s.ficha().is_some() && l.ancho >= super::resultados::DOS_COLUMNAS {
        // Con su raya, y un punto por si el panel no mide un número entero.
        s.ancho_detalle + 2.0
    } else {
        0.0
    };
    ancho_panel(s, l) - ficha - 2.0 * margen(l)
}

/// Cuántas tarjetas caben por fila y cuánto mide cada una.
fn medidas(s: &State, l: &Lienzo) -> (usize, f32) {
    let sitio = sitio(s, l).min(ESCAPARATE);
    let columnas = (((sitio + HUECO) / (TARJETA + HUECO)).floor() as usize).max(if l.compacto {
        2
    } else {
        1
    });
    let ancho = (sitio - HUECO * (columnas - 1) as f32) / columnas as f32;
    (columnas, ancho.floor())
}

/// El hueco de una tarjeta que aún no ha llegado. Mide lo que ella, renglón a renglón: al llegar no se mueve nada.
fn por_llegar(l: &Lienzo, i: usize, ancho: f32) -> El {
    let renglon = |parte: f32, alto: f32, renglon: f32| {
        row().h(renglon).items_center().child(
            Skeleton::new()
                .width(ancho * parte)
                .height(alto)
                .build(&l.k),
        )
    };
    let menor = l.k.ty.text_small.line_height;
    col()
        .key(format!("por-llegar-{i}"))
        .w(ancho)
        .gap(10.0)
        .child(
            col()
                .w_full()
                .gap(8.0)
                .child(
                    Skeleton::new()
                        .width(ancho)
                        .height((ancho * 0.6).floor())
                        .build(&l.k),
                )
                .child(
                    col()
                        .w_full()
                        .gap(3.0)
                        .child(renglon(0.7, 12.0, l.k.ty.ui_medium.line_height))
                        .child(renglon(0.5, 9.0, menor))
                        .child(renglon(0.3, 9.0, menor)),
                ),
        )
        .child(
            Skeleton::new()
                .width(ancho)
                .height(l.k.text_size(28.0))
                .build(&l.k),
        )
}

/// La tarjeta de un juego: qué es, si funciona aquí y un botón.
fn tarjeta(s: &State, l: &Lienzo, r: &Resultado, ancho: f32, con_encaje: bool) -> El {
    let nada = Juego::default();
    let j = r.juego.as_ref().unwrap_or(&nada);
    let titulo = obra::de_resultado(r);
    let (mut primera, mut segunda) = (Vec::<String>::new(), Vec::<String>::new());
    match &j.regalo {
        Some(regalo) => {
            primera.push(juegos::cuando_acaba(regalo.hasta, consultor::ahora()));
            primera.push(regalo.tienda.to_owned());
            // Las tiendas no lo dicen en sus listas.
            if j.genero.is_none() && j.idioma.is_none() && r.hit.size.is_none() {
                segunda.push(t!("Género, idioma y tamaño: no constan").to_owned());
            }
        }
        None => {
            primera.push(
                j.genero
                    .clone()
                    .unwrap_or_else(|| t!("Género: no consta").into()),
            );
            primera.push(
                j.idioma
                    .as_deref()
                    .map(juegos::idiomas_dichos)
                    .unwrap_or_else(|| t!("Idioma: no consta").into()),
            );
        }
    }
    if segunda.is_empty() {
        segunda.push(
            r.hit
                .size
                .map_or_else(|| t!("Tamaño: no consta").to_owned(), formato::tamano),
        );
        // De los que se juegan al momento, que sus autores los regalan lo dice su apartado.
        if r.partida().is_none() {
            segunda.push(juegos::permiso(&j.permiso).to_owned());
        }
    }
    let (primera, segunda) = (primera.join(" · "), segunda.join(" · "));
    let abrir = r.clone();
    let freno = jugar::freno(s, r);
    let boton = match (jugar::marcha(s, r), r.partida().is_some()) {
        (Some(marcha), _) => avance(s, l, &marcha),
        (None, true) if freno == Some(Freno::Analizandose) => avance(s, l, &analizandose()),
        (None, true) if freno.is_some() => {
            let destino = r.clone();
            Button::new(t!("Ver qué ha pasado"))
                .on_press(move |s: &mut State| s.abrir_ficha(&destino))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Ver qué ha pasado con {titulo}")))
                .key("ver-freno")
                .w_full()
        }
        (None, true) => {
            let destino = r.clone();
            Button::new(t!("Jugar"))
                .icon(&icons::SEGUIR)
                .on_press(move |s: &mut State| jugar::jugar(s, &destino))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Jugar a {titulo}")))
                .key("jugar")
                .w_full()
        }
        (None, false) => match r.web() {
            Some(web) => Button::new(t!("Ver en la tienda"))
                .icon(&icons::ABRIR)
                .on_press(abrir_web(web.to_owned()))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Ver {titulo} en la tienda")))
                .key("ver-tienda")
                .w_full(),
            None => el(),
        },
    };
    let frenado = match &freno {
        Some(Freno::NoLimpia { id, .. }) => s.verificaciones.get(id).map(jugar::no_se_abre),
        _ => None,
    };
    let motivo = frenado.map(str::to_owned).or_else(|| jugar::fallo(s, r));
    let fallo = motivo.map(|motivo| {
        text(motivo)
            .font(l.k.ty.text_small)
            .color(l.tk.bad)
            .wrap()
            .live_region(LiveRegion::Polite)
    });
    col()
        .key(format!("juego-{}", r.clave()))
        .role("listitem")
        .w(ancho)
        .gap(10.0)
        .child(
            col()
                .key("abrir-juego")
                .role("button")
                .label(crate::idioma::dicho(format!(
                    "{titulo}, {}, {}, {}",
                    undaload_idioma::frase(&primera),
                    undaload_idioma::frase(&segunda),
                    dicho(j.encaje)
                )))
                .w_full()
                .gap(8.0)
                .radius(l.tk.r_ctl)
                .press_scale(0.985)
                .on_press(move |s: &mut State| s.abrir_ficha(&abrir))
                .child(portada(s, l, r, [ancho, (ancho * 0.6).floor()], l.tk.r_ctl))
                .child(
                    col()
                        .w_full()
                        .gap(3.0)
                        .child(
                            text(titulo.clone())
                                .font(l.k.ty.ui_medium)
                                .color(l.tk.tinta[0])
                                .truncate()
                                .help(crate::idioma::dicho(titulo)),
                        )
                        .child(dato(l, primera))
                        .child(dato(l, segunda))
                        .children(con_encaje.then(|| encaje(l, j.encaje))),
                ),
        )
        .child(boton)
        .children(fallo)
}

/// El icono de jugar en una fila de la lista.
pub(super) fn icono_de_jugar(s: &State, l: &Lienzo, r: &Resultado, de: &str) -> El {
    let destino = r.clone();
    if jugar::freno(s, r).is_some() {
        // No se ofrece jugar a lo que no se va a abrir: su ficha dice por qué y qué se puede hacer.
        return rune_kit::IconButton::new(&icons::ALERTA)
            .variant(rune_kit::IconButtonVariant::GhostMuted)
            .control_size(rune_kit::ControlSize::Large)
            .dice(tf!("Ver qué ha pasado con {de}{}", r.hit.title))
            .on_press(move |s: &mut State| s.abrir_ficha(&destino))
            .build(&l.k);
    }
    rune_kit::IconButton::new(&icons::SEGUIR)
        .variant(rune_kit::IconButtonVariant::GhostMuted)
        .control_size(rune_kit::ControlSize::Large)
        .dice_corto(t!("Jugar"), tf!("Jugar a {de}{}", r.hit.title))
        .on_press(move |s: &mut State| jugar::jugar(s, &destino))
        .build(&l.k)
}
