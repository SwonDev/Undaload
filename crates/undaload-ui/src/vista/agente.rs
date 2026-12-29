//! Una tarea del asistente: qué está haciendo ahora, lo que lleva hecho recogido en un renglón, y el permiso en
//! el sitio, con lo que va a pasar si se acepta. Se entiende sin leer un registro.

use crate::idioma::text;
use rune::{El, SurfaceFit, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, TextInput};
use undaload_brain::agente::Respuesta;
use undaload_brain::agente::envio::Envio;
use undaload_brain::agente::permiso::{Alcance, Porque};
use undaload_brain::agente::recibo::Recibo;
use undaload_brain::agente::ventana::{NO, SI};

use super::Lienzo;
use super::marea::olita;
use super::piezas::{dato, principal};
use crate::agente::mcp::{self, Formulario};
use crate::agente::{self, Cita, DePaso, Estado, Foto, Paso, Permiso, Tarjeta, Trabajo};
use crate::formato;
use crate::icons;
use crate::state::{Dialogo, State};

/// Lado del hueco de la señal de cada paso: el mismo que en un plan, para que se lean igual.
const SENAL: f32 = 28.0;

/// La tarjeta de una tarea. Sin nada que enseñar (contestó sin hacer nada) no hay tarjeta. `espera`: sigue sola en
/// cuanto quepa el modelo, y por qué se dice debajo.
pub fn tarjeta(s: &State, l: &Lienzo, t: &Trabajo, espera: bool) -> Option<El> {
    let hechos: Vec<(usize, &Paso)> = t
        .pasos
        .iter()
        .enumerate()
        .filter(|(_, p)| p.marcha != DePaso::EnMarcha)
        .collect();
    let mut partes: Vec<El> = Vec::new();
    if let Some(ahora) = ahora(l, t) {
        partes.push(ahora);
    }
    if let Some(p) = &t.permiso {
        partes.push(permiso(s, l, t.id, p));
    }
    if !hechos.is_empty() {
        partes.push(lo_hecho(l, t, &hechos));
    }
    if let Some(aviso) = pregunta_tras_leer(l, t) {
        partes.push(aviso);
    }
    if let Some(pie) = pie(l, t).filter(|_| !espera) {
        partes.push(pie);
    }
    if partes.is_empty() {
        return None;
    }
    let caja = col()
        .key(format!("tarea-{}", t.id))
        .role("group")
        .label(t!("Lo que hace Undine"))
        .w_full()
        .px(18.0)
        .py(14.0)
        .gap(14.0)
        .radius(l.tk.r_card)
        .fill(l.tk.fill[0])
        .border(1.0, l.tk.line[0])
        .children(partes);
    Some(caja)
}

/// El paso de ahora. Se para desde el cuadro de escribir, que está siempre a la vista.
fn ahora(l: &Lienzo, t: &Trabajo) -> Option<El> {
    if !t.en_marcha() || t.permiso.is_some() {
        return None;
    }
    let paso = t.pasos.last().filter(|p| p.marcha == DePaso::EnMarcha);
    let (dibujo, que, debajo) = match paso {
        Some(p) => (
            icon(p.icono, 18.0).color(l.tk.accent),
            p.que.clone(),
            p.manejando.or(t.esperando()).unwrap_or(t!("En ello")),
        ),
        None if t.ocupado => (
            olita(l),
            t!("El modelo está ocupado con otra app").to_owned(),
            t!("Espero mi turno y sigo"),
        ),
        None if t.hace_sitio => (
            olita(l),
            t!("Repasando lo que va").to_owned(),
            t!("En ello"),
        ),
        None => (olita(l), t!("Pensando el siguiente paso").to_owned(), ""),
    };
    Some(
        row()
            .key("ahora")
            .w_full()
            .gap(10.0)
            .items_center()
            .child(el().w(SENAL).h(20.0).center().child(dibujo))
            .child(
                col()
                    .key("paso-de-ahora")
                    .role("status")
                    .live_region(rune::LiveRegion::Polite)
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(que)
                            .font(l.k.ty.ui_medium)
                            .color(l.tk.tinta[0])
                            .wrap_anywhere(),
                    )
                    .children((!debajo.is_empty()).then(|| dato(l, debajo).max_lines(0))),
            ),
    )
}

/// Lo que va a hacer, dónde y qué pasa si se acepta. Las palabras son de la app; lo que venga de fuera, entre
/// comillas.
fn permiso(s: &State, l: &Lienzo, id: u64, p: &Permiso) -> El {
    let t = &p.tarjeta;
    let detalle = |texto: String| {
        text(texto)
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .wrap_anywhere()
    };
    // Lo que se manda ya se dice en «qué pasa», salvo que sea justo por lo que se pregunta.
    let sale = (p.porque == Porque::SaleAlgo).then(|| {
        let que: Vec<String> = p.sale.iter().map(|t| tf!("«{t}»")).collect();
        tf!("Saldría de este Mac este texto: {}.", que.join(", "))
    });
    let aviso = match p.porque {
        Porque::SinSaber => {
            Some(t!("Undaload se cerró mientras lo hacía: puede que ya esté hecho.").to_owned())
        }
        _ if p.leido.is_empty() => None,
        _ => Some(tf!(
            "Antes ha leído {}, que no has escrito tú. Acepta solo si es lo que querías.",
            enumerar(&p.leido)
        )),
    };
    let texto = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(
            text(t.que.clone())
                .role("heading")
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap_anywhere(),
        )
        .children((!t.donde.is_empty()).then(|| detalle(t.donde.clone())))
        .children(p.foto.as_ref().map(|f| la_pagina(l, id, f)))
        .children((!t.lista.is_empty()).then(|| lista_entera(l, id, t, p.con_lista)))
        .children((!t.pasa.is_empty()).then(|| detalle(t.pasa.clone())))
        .children(sale.map(detalle))
        .children(
            t.envio
                .as_ref()
                .map(|e| lo_que_se_manda(l, id, e, p.falta_por_ver())),
        )
        .children(aviso.map(|a| advertencia(l, 14.0, a).pt(4.0)));
    // El «no» va siempre junto al «sí», también cuando no caben los tres en un renglón.
    let mut botones = row().w_full().gap(8.0).justify_end().flex_wrap();
    if let Some(todo) = &t.todo {
        botones = botones.child(
            Button::new(crate::idioma::dicho(todo.clone()))
                .on_press(move |s: &mut State| agente::aceptar(s, id, Alcance::LaTarea))
                .build(&l.k)
                .key(format!("permiso-todo-{id}")),
        );
    }
    let no = Button::new(t!("No"))
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut State| agente::responder(s, id, Respuesta::No))
        .build(&l.k)
        .label(crate::idioma::dicho(tf!("No: {}", t.que)))
        .key(format!("permiso-no-{id}"));
    // Después de leer algo de otros no se invita a aceptar: el botón deja de ser el que más se ve.
    let verbo = if p.falta_por_ver() {
        t!("Ver todo lo que se manda")
    } else {
        t.verbo
    };
    let si = Button::new(crate::idioma::dicho(verbo));
    // Con algo escrito manda lo que se escribe: el que más se ve es el de enviarlo.
    let si = if p.leido.is_empty() && s.borrador.text.trim().is_empty() {
        si.skin(principal(&l.k, &l.tk))
    } else {
        si
    };
    let si = si
        .on_press(move |s: &mut State| agente::aceptar(s, id, Alcance::EstaVez))
        .build(&l.k)
        .label(crate::idioma::dicho(format!("{verbo}: {}", t.que)))
        .key(format!("permiso-si-{id}"));
    botones = botones.child(row().gap(8.0).child(no).child(si));
    col()
        .key(format!("permiso-{id}"))
        .role("group")
        .label(t!("Te pide permiso"))
        .w_full()
        .gap(12.0)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_start()
                .child(
                    el().w(SENAL)
                        .h(20.0)
                        .center()
                        .child(icon(t.icono, 18.0).color(l.tk.accent)),
                )
                .child(texto),
        )
        .child(botones)
}

/// La página que se lleva en segundo plano. Va debajo de los datos, y diciendo qué es: dentro puede haber pintada otra
/// tarjeta como esta.
fn la_pagina(l: &Lienzo, id: u64, f: &Foto) -> El {
    // De ancho, plegada; de alto, abierta: una página larga no se lleva por delante los botones.
    const PEQUENA: f32 = 220.0;
    const ALTO: f32 = 480.0;
    let caben = if f.grande { ALTO } else { PEQUENA / f.forma };
    let dicho = if f.grande {
        t!("Ver la página más pequeña")
    } else {
        t!("Ver la página más grande")
    };
    let foto = el()
        .key(format!("permiso-foto-{id}"))
        .role("button")
        .label(dicho)
        .w_full()
        .aspect_fit(f.forma)
        .max_h(caben)
        .radius(l.tk.r_ctl)
        .clip_rounded(l.tk.r_ctl)
        .border(1.0, l.tk.line[1])
        .press_scale(0.99)
        .focusable(true)
        .on_press(move |s: &mut State| agente::alternar_la_foto(s, id))
        .pixels_fit(&f.pixeles, SurfaceFit::Fill);
    col()
        .w_full()
        .gap(6.0)
        .py(6.0)
        .child(
            text(t!("Así se ve la página ahora"))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1]),
        )
        .child(foto)
}

/// Todo a lo que toca, para mirarlo antes de decir que sí.
fn lista_entera(l: &Lienzo, id: u64, t: &Tarjeta, abierta: bool) -> El {
    /// Entre el borde y la primera.
    const AIRE: f32 = 10.0;
    // Un archivo que se va a guardar enseña lo que pone, y no una lista de cosas.
    let es_un_texto = std::ptr::eq(t.icono, &icons::DOCUMENTO);
    let rotulo = match (es_un_texto, abierta) {
        (false, true) => t!("Ocultar la lista"),
        (false, false) => t!("Ver la lista entera"),
        (true, true) => t!("Ocultar el texto"),
        (true, false) => t!("Ver lo que pone"),
    };
    let abrir = Button::new(crate::idioma::dicho(rotulo))
        .variant(ButtonVariant::Ghost)
        .control_size(rune_kit::ControlSize::Small)
        .on_press(move |s: &mut State| agente::alternar_la_lista(s, id))
        .build(&l.k)
        .expanded(abierta)
        .key(format!("permiso-lista-{id}"));
    // Baja, para que se siga viendo encima qué se acepta. Si no cabe, la última asoma por la mitad: se ve que hay más.
    let renglon = l.k.ty.text_small.line_height;
    let caben = (((l.alto * 0.22).clamp(120.0, 200.0) - AIRE) / renglon - 0.5).floor();
    let todas = abierta.then(|| {
        col()
            .key(format!("lista-entera-{id}"))
            .role("group")
            .label(if es_un_texto {
                t!("Lo que pone")
            } else {
                t!("Lista entera")
            })
            .w_full()
            .px(12.0)
            .py(AIRE)
            .radius(l.tk.r_card)
            .fill(l.tk.fill[0])
            .max_h(AIRE + (caben + 0.5) * renglon)
            .scroll(rune::ScrollSpec::default())
            .child(
                text(t.lista.join("\n"))
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[0])
                    .wrap_anywhere()
                    .selectable(true),
            )
    });
    col()
        .w_full()
        .gap(6.0)
        // Lo que se dice debajo no va pegado a ella.
        .pb(if abierta { 8.0 } else { 0.0 })
        .child(row().ml(-12.0).child(abrir))
        .children(todas)
}

/// Lo que se le manda a un servidor de otros: adónde va y cada campo con todo lo que lleva. Si es largo sale
/// plegado, dice cuánto falta y hasta que se abre no se puede mandar.
fn lo_que_se_manda(l: &Lienzo, id: u64, e: &Envio, plegado: bool) -> El {
    /// Lo que se ve de cada campo sin abrirlo.
    const ASOMA: usize = 160;
    let menor = |t: String| text(t).font(l.k.ty.text_small).color(l.tk.tinta[1]);
    let dato = |nombre: &str, valor: String| {
        col()
            .w_full()
            .gap(1.0)
            .child(menor(nombre.to_owned()).wrap_anywhere())
            .child(
                text(valor)
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[0])
                    .wrap_anywhere()
                    .selectable(true),
            )
    };
    let campos = e.campos.iter().map(|(nombre, valor)| {
        let asoma: String = valor.chars().take(ASOMA).collect();
        let primera = asoma.lines().next().unwrap_or_default();
        let valor = if valor.is_empty() {
            t!("(vacío)").to_owned()
        } else if plegado && primera.len() < valor.len() {
            format!("{primera} (…)")
        } else {
            valor.clone()
        };
        dato(nombre, valor)
    });
    let letras = formato::cantidad(e.letras() as u64);
    let cuanto = if plegado {
        Some(tf!(
            "Aquí solo asoma el principio: son {letras} letras. Ábrelo para mandarlo."
        ))
    } else {
        e.es_largo()
            .then(|| tf!("Son {letras} letras. Baja hasta el final para leerlo todo."))
    };
    let quitados = (e.quitados > 0).then(|| {
        tf!(
            "Llevaba {} caracteres que no se ven. Se han quitado y no se mandan.",
            formato::cantidad(e.quitados as u64)
        )
    });
    let mut lista = col().key(format!("envio-campos-{id}")).w_full().gap(10.0);
    if e.campos.is_empty() {
        lista = lista.child(menor(t!("No se le manda ningún dato.").to_owned()));
    }
    lista = lista.children(campos);
    if !plegado && e.es_largo() {
        lista = lista
            .max_h((l.alto * 0.4).clamp(160.0, 320.0))
            .scroll(rune::ScrollSpec::default());
    }
    col()
        .key(format!("envio-{id}"))
        .role("group")
        .label(t!("Lo que se manda"))
        .w_full()
        .gap(10.0)
        .pt(4.0)
        .child(dato(t!("Herramienta"), e.herramienta.clone()))
        .child(
            col()
                .w_full()
                .gap(8.0)
                .px(12.0)
                .py(10.0)
                .radius(l.tk.r_card)
                .fill(l.tk.fill[0])
                .child(lista)
                .children(cuanto.map(|t| menor(t).wrap())),
        )
        .children(quitados.map(|q| advertencia(l, 14.0, q)))
        // Al final, junto a los botones: es lo último que se mira antes de mandarlo.
        .child(dato(t!("Se manda a"), e.destino.clone()))
}

/// `hueco`: lo que ocupa su señal, para que caiga en la misma columna que las de alrededor.
fn advertencia(l: &Lienzo, hueco: f32, texto: String) -> El {
    row()
        .gap(if hueco < SENAL { 6.0 } else { 10.0 })
        .items_start()
        .child(
            el().w(hueco)
                .h(18.0)
                .center()
                .child(icon(&icons::ALERTA, 14.0).color(l.tk.warn)),
        )
        .child(
            text(texto)
                .font(l.k.ty.text_small)
                .color(l.tk.warn)
                .wrap_anywhere()
                .min_w(0.0)
                .grow(1.0),
        )
}

/// Una pregunta hecha después de leer algo de otros puede ser cosa suya: se dice junto a ella.
fn pregunta_tras_leer(l: &Lienzo, t: &Trabajo) -> Option<El> {
    if t.estado != Estado::Pregunta {
        return None;
    }
    let leido = t.leido();
    (!leido.is_empty()).then(|| {
        let que = enumerar(leido);
        advertencia(
            l,
            SENAL,
            tf!("Antes de preguntarte ha leído {que}, que no has escrito tú. Puede que lo pida ese texto."),
        )
        .key("pregunta-tras-leer")
    })
}

/// «el LÉEME», «el LÉEME y la página»; con muchos, los dos últimos y cuántos más.
pub(crate) fn enumerar(cosas: &[String]) -> String {
    match cosas {
        [] => String::new(),
        [una] => una.clone(),
        [una, otra] => tf!("{una} y {otra}"),
        [.., una, otra] => tf!("{una}, {otra} y {} más", cosas.len() - 2),
    }
}

/// Lo hecho, en un renglón que se despliega. Lo que no salió bien se ve siempre.
fn lo_hecho(l: &Lienzo, t: &Trabajo, hechos: &[(usize, &Paso)]) -> El {
    let id = t.id;
    let salio = |p: &Paso| p.marcha == DePaso::Hecho;
    let bien = hechos.iter().filter(|(_, p)| salio(p) && !p.mira).count();
    let miradas = hechos.iter().filter(|(_, p)| salio(p) && p.mira).count();
    let abierta = t.desplegada;
    let resumen = resumen(bien, miradas);
    let punta = if abierta {
        &icons::PUNTA_ABAJO
    } else {
        &icons::DESPLEGAR
    };
    // Lo que espera un sí ya lo dice la tarjeta de arriba, entero.
    let esperan = t.permiso.is_some();
    // Recogida, a la vista queda lo que falló o se negó, lo que ha dejado algo que leer y lo que se puede devolver.
    let visibles = hechos
        .iter()
        .filter(|(_, p)| !(esperan && p.marcha == DePaso::Falta))
        .filter(|(_, p)| {
            abierta
                || (t.con_recibo && !t.en_marcha() && !p.mira)
                || !salio(p)
                || !p.nota.is_empty()
                || !p.cambios.is_empty()
                || !p.en_la_web.is_empty()
        })
        .map(|(n, p)| paso(l, t, *n, p));
    let mut caja = col().key("lo-hecho").w_full().gap(8.0);
    if !resumen.is_empty() {
        caja = caja.child(
            row()
                .key(format!("desplegar-{id}"))
                .role("button")
                .label(crate::idioma::dicho(format!(
                    "{resumen}. {}",
                    if abierta {
                        t!("Recoger")
                    } else {
                        t!("Ver cada paso")
                    }
                )))
                .expanded(abierta)
                .w_full()
                .min_h(l.k.text_size(24.0))
                .gap(10.0)
                .items_center()
                .radius(l.tk.r_ctl)
                .hover_fill(l.tk.fill[0])
                .on_press(move |s: &mut State| {
                    let trabajo = s.agente.trabajos.iter_mut().find(|t| t.id == id);
                    if let Some(t) = trabajo {
                        t.desplegada = !t.desplegada;
                    }
                })
                .child(
                    el().w(SENAL)
                        .h(20.0)
                        .center()
                        .child(icon(punta, 12.0).color(l.tk.tinta[1])),
                )
                .child(
                    text(resumen)
                        .font(l.k.ty.text_small)
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[1]),
                ),
        );
    }
    caja.child(
        col()
            .key("pasos-hechos")
            .role("list")
            .label(t!("Pasos"; "de un encargo"))
            .w_full()
            .gap(8.0)
            .children(visibles),
    )
}

pub(crate) fn resumen(bien: usize, miradas: usize) -> String {
    let hecho = |n: usize| match n {
        0 => String::new(),
        1 => t!("1 cosa hecha").to_owned(),
        n => tf!("{} cosas hechas", formato::cantidad(n as u64)),
    };
    let mirado = |n: usize| match n {
        0 => String::new(),
        1 => t!("1 consulta").to_owned(),
        n => tf!("{} consultas", formato::cantidad(n as u64)),
    };
    let partes: Vec<String> = [hecho(bien), mirado(miradas)]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect();
    partes.join(" · ")
}

/// Lo que ha tocado en una web, en orden. Los nombres los pone ella: van entre comillas.
fn tocado(l: &Lienzo, id: u64, n: usize, p: &Paso) -> Option<El> {
    (!p.en_la_web.is_empty()).then(|| {
        col()
            .key(format!("en-la-web-{id}-{n}"))
            .role("list")
            .label(t!("Lo que ha tocado en la página"))
            .w_full()
            .gap(2.0)
            .children(p.en_la_web.iter().map(|t| {
                text(t.clone())
                    .role("listitem")
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .wrap_anywhere()
            }))
    })
}

/// Lo que ha cambiado en otra app, y el botón que lo devuelve. Los nombres los pone la ventana: van entre comillas.
fn cambiado(l: &Lienzo, t: &Trabajo, n: usize, p: &Paso) -> Option<El> {
    if p.cambios.is_empty() {
        return None;
    }
    let id = t.id;
    let cada = p.cambios.iter().map(|c| {
        let dicho = match (c.antes.as_str(), c.despues.as_str()) {
            (NO, SI) => tf!("«{}», encendido", c.rotulo),
            (SI, NO) => tf!("«{}», apagado", c.rotulo),
            ("", despues) => tf!("«{}», en «{despues}»", c.rotulo),
            (antes, despues) => tf!("«{}», de «{antes}» a «{despues}»", c.rotulo),
        };
        text(dicho)
            .role("listitem")
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .wrap_anywhere()
    });
    // Con la tarea en marcha las manos son suyas.
    let devolver = (!t.en_marcha() && p.manejando.is_none()).then(|| {
        Button::new(t!("Volver a como estaba"))
            .on_press(move |s: &mut State| agente::manos::devolver(s, id, n))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Volver a como estaba: {}", p.que)))
            .key(format!("devolver-{id}-{n}"))
    });
    Some(
        col()
            .w_full()
            .gap(8.0)
            .items_start()
            .child(
                col()
                    .key(format!("cambios-{id}-{n}"))
                    .role("list")
                    .label(t!("Lo que ha cambiado"))
                    .w_full()
                    .gap(2.0)
                    .children(cada),
            )
            .children(devolver),
    )
}

fn paso(l: &Lienzo, t: &Trabajo, n: usize, p: &Paso) -> El {
    let id = t.id;
    let (color, tinta, como) = match p.marcha {
        DePaso::Hecho | DePaso::EnMarcha => {
            let empezado = matches!(p.queda, Some(Recibo::Empezado(_)));
            let como = if empezado {
                t!("empezado")
            } else {
                t!("hecho")
            };
            (l.tk.tinta[1], l.tk.tinta[1], como)
        }
        DePaso::Fallido => (l.tk.warn, l.tk.tinta[0], t!("no se pudo")),
        DePaso::Negado if p.nota.is_empty() => (l.tk.tinta[2], l.tk.tinta[2], t!("dijiste que no")),
        DePaso::Negado | DePaso::SinHacer => (l.tk.tinta[2], l.tk.tinta[2], t!("sin hacer")),
        DePaso::Falta => (l.tk.warn, l.tk.tinta[0], t!("falta que digas que sí")),
        DePaso::Rechazado => (l.tk.tinta[2], l.tk.tinta[2], t!("no lo he hecho")),
        DePaso::TeToca => (l.tk.warn, l.tk.tinta[0], t!("te toca a ti")),
        DePaso::SinSaber => (l.tk.tinta[2], l.tk.tinta[1], t!("sin comprobar")),
    };
    let dibujo = match p.marcha {
        DePaso::Fallido => &icons::ALERTA,
        DePaso::Negado | DePaso::Rechazado | DePaso::SinHacer => &icons::QUITAR,
        DePaso::Falta | DePaso::TeToca | DePaso::SinSaber => &icons::PENDIENTE,
        _ => p.icono,
    };
    let detalle = match (p.marcha, p.nota.is_empty()) {
        _ if p.manejando.is_some() => p.manejando.unwrap_or_default().to_owned(),
        (DePaso::Fallido, true) => t!("No se ha podido").to_owned(),
        (DePaso::Negado, true) => t!("Dijiste que no").to_owned(),
        (DePaso::Falta, true) => t!("Falta que digas que sí").to_owned(),
        (DePaso::SinHacer, true) => t!("Se ha quedado sin hacer").to_owned(),
        (DePaso::TeToca, true) => t!("Te toca a ti: lo tienes delante").to_owned(),
        (DePaso::SinSaber, true) => t!("No he podido comprobar cómo ha quedado").to_owned(),
        (DePaso::Rechazado, _) => t!("Lo pedía un texto de otros: no lo he hecho").to_owned(),
        _ => p.nota.clone(),
    };
    row()
        .key(format!("hecho-{id}-{n}"))
        .role("listitem")
        .label(crate::idioma::dicho(format!("{}: {como}", p.que)))
        .w_full()
        .gap(10.0)
        .items_start()
        .child(
            el().w(SENAL)
                .h(20.0)
                .center()
                .child(icon(dibujo, 16.0).color(color)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(p.que.clone())
                        .font(l.k.ty.ui)
                        .color(tinta)
                        .wrap_anywhere(),
                )
                .children((!detalle.is_empty()).then(|| {
                    text(detalle)
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[1])
                        .wrap_anywhere()
                        .selectable(true)
                }))
                .children(tocado(l, id, n, p))
                .children(cambiado(l, t, n, p)),
        )
        .children(deshacer(l, t, n, p))
}

/// Lo que ha cambiado en Undaload se deja como estaba desde aquí mismo.
fn deshacer(l: &Lienzo, t: &Trabajo, n: usize, p: &Paso) -> Option<El> {
    let id = t.id;
    (!t.en_marcha() && !p.vuelta.is_empty()).then(|| {
        let boton = Button::new(t!("Deshacer"))
            .variant(ButtonVariant::Ghost)
            .control_size(rune_kit::ControlSize::Small)
            .on_press(move |s: &mut State| agente::encargarse::deshacer(s, id, n))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Deshacer: {}", p.que)))
            .key(format!("deshacer-{id}-{n}"));
        // Del alto de su renglón: así queda a la altura de lo que deshace.
        el().h(20.0).center().child(boton)
    })
}

/// Si se quedó a medias, por qué y seguir.
fn pie(l: &Lienzo, t: &Trabajo) -> Option<El> {
    let id = t.id;
    let (motivo, color, dibujo) = match &t.estado {
        Estado::Cortada(motivo) => (motivo.clone(), l.tk.warn, &icons::ALERTA),
        Estado::Parada if !t.pasos.is_empty() => (
            t!("Se quedó aquí").to_owned(),
            l.tk.tinta[1],
            &icons::PAUSAR,
        ),
        _ => return None,
    };
    Some(
        row()
            .key("a-medias")
            .w_full()
            .gap(10.0)
            .items_center()
            .flex_wrap()
            .child(
                row()
                    .gap(10.0)
                    .items_center()
                    .min_w(200.0)
                    .grow(1.0)
                    .child(
                        el().w(SENAL)
                            .h(20.0)
                            .center()
                            .child(icon(dibujo, 16.0).color(color)),
                    )
                    .child(
                        text(motivo)
                            .font(l.k.ty.text_small)
                            .color(color)
                            .wrap()
                            .min_w(0.0)
                            .grow(1.0),
                    ),
            )
            .child(
                Button::new(t!("Seguir donde lo dejó"))
                    .on_press(move |s: &mut State| agente::retomar(s, id))
                    .build(&l.k)
                    .key(format!("retomar-{id}")),
            ),
    )
}

/// Lo que dice un texto de otros: de quién es va delante, para que no parezca que lo dice el asistente.
pub fn cita(l: &Lienzo, id: u64, n: usize, c: &Cita) -> El {
    col()
        .key(format!("cita-{id}-{n}"))
        .role("group")
        .label(crate::idioma::dicho(tf!("Lo que dice «{}»", c.de)))
        .w_full()
        .gap(4.0)
        .px(14.0)
        .py(10.0)
        .radius(l.tk.r_card)
        .fill(l.tk.fill[0])
        .child(
            row()
                .gap(6.0)
                .items_center()
                .child(icon(&icons::DOCUMENTO, 14.0).color(l.tk.tinta[1]))
                .child(
                    text(tf!("Según «{}»", c.de))
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[1])
                        .truncate()
                        .min_w(0.0),
                ),
        )
        .child(
            text(c.dicho.clone())
                .font(l.k.ty.body)
                .color(l.tk.tinta[0])
                .wrap_anywhere()
                .selectable(true),
        )
}

/// Respuestas que se pueden pulsar en vez de escribir.
pub fn opciones(
    l: &Lienzo,
    clave: &str,
    opciones: &[String],
    al_pulsar: impl Fn(&mut State, &str, &mut Tx) + Clone + 'static,
) -> El {
    row()
        .key(format!("opciones-{clave}"))
        .role("group")
        .label(t!("Respuestas"))
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .children(opciones.iter().enumerate().map(|(n, opcion)| {
            let (suya, hacer) = (opcion.clone(), al_pulsar.clone());
            Button::new(crate::idioma::dicho(opcion.clone()))
                .on_press(move |s: &mut State, tx: &mut Tx| hacer(s, &suya, tx))
                .build(&l.k)
                .key(format!("opcion-{clave}-{n}"))
        }))
}

/// El cuadro para añadir un servidor de herramientas.
pub fn servidor(l: &Lienzo, f: &Formulario) -> super::dialogos::Partes {
    let campo = |de: &rune::TextEdit,
                 nombre: &'static str,
                 ayuda: &'static str,
                 clave: &'static str,
                 cual: fn(&mut Formulario) -> &mut rune::TextEdit| {
        TextInput::new(de)
            .plain()
            .label(crate::idioma::dicho(nombre))
            .placeholder(super::piezas::ayuda(ayuda))
            .width(None)
            .on_edit(move |s: &mut State| match &mut s.dialogo {
                Some(Dialogo::ServidorMcp(f)) => cual(f),
                _ => &mut s.consulta,
            })
            .on_submit(mcp::anadir)
            .build(&l.k)
            .key(clave)
    };
    let con_nombre = |nombre: &'static str, campo: El| {
        col()
            .w_full()
            .gap(6.0)
            .child(text(nombre).font(l.k.ty.text_small).color(l.tk.tinta[1]))
            .child(super::dialogos::hueco(l, campo))
    };
    let dice = match &f.fallo {
        _ if f.probando => row()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Probando si contesta"))),
        Some(motivo) => super::piezas::estado(l, &icons::ALERTA, motivo.clone(), l.tk.bad),
        None => text(
            t!("Un programa se queda encerrado: lee su carpeta y no sale a Internet. Una dirección va por tu VPN \
             si has elegido una, y no se usa con la búsqueda privada."),
        )
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[1])
        .w_full()
        .wrap(),
    };
    let cuerpo = col()
        .w_full()
        .gap(14.0)
        .child(con_nombre(
            t!("Nombre"),
            campo(
                &f.nombre,
                t!("Nombre"),
                t!("Calendario"),
                "mcp-nombre",
                |f| &mut f.nombre,
            ),
        ))
        .child(con_nombre(
            t!("Dirección o programa"),
            campo(
                &f.donde,
                t!("Dirección o programa"),
                t!("https://…/mcp o /ruta/del/programa"),
                "mcp-donde",
                |f| &mut f.donde,
            ),
        ))
        .child(con_nombre(
            t!("Clave, si pide una"),
            campo(
                &f.clave,
                t!("Clave"),
                t!("Se guarda en el Llavero"),
                "mcp-clave",
                |f| &mut f.clave,
            ),
        ))
        .child(dice);
    let pie = super::dialogos::botones(
        l,
        Button::new(t!("Añadir"))
            .skin(principal(&l.k, &l.tk))
            .disabled(
                f.probando || f.nombre.text.trim().is_empty() || f.donde.text.trim().is_empty(),
            )
            .on_press(mcp::anadir)
            .build(&l.k)
            .key("anadir-servidor"),
    );
    (
        t!("Más herramientas para Undine"),
        t!(
            "Un servidor MCP le da cosas que hacer fuera de Undaload. Añade solo los que conozcas: lo que le mandes \
         lo ve quien lo lleva."
        ),
        cuerpo,
        pie,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_hecho_se_cuenta_en_un_renglon() {
        assert_eq!(resumen(0, 0), "");
        assert_eq!(resumen(1, 0), "1 cosa hecha");
        assert_eq!(resumen(2, 1), "2 cosas hechas · 1 consulta");
        let de = |n: usize| -> Vec<String> { (0..n).map(|i| format!("«{i}»")).collect() };
        assert_eq!(enumerar(&de(1)), "«0»");
        assert_eq!(enumerar(&de(2)), "«0» y «1»");
        assert_eq!(enumerar(&de(4)), "«2», «3» y 2 más");
    }
}
