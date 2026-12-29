//! Antes de enseñar lo que dice de una obra, o de algo de internet, se mira si sale de lo que ha leído: en qué idioma está, lo que dura, de
//! qué año es, que no existe. Lo que no se sostiene se quita antes de que se lea. Con la respuesta ya a la vista no se corrige nada: decir
//! que no a algo que era verdad hace más daño que lo que evita. De lo que ha hecho ella hablan los recibos, y no lo juzga nadie.

use std::time::Duration;

use undaload_brain::agente::cerebro::Dicho;
use undaload_brain::agente::sostiene::{self, Suelta};

use super::{Noticia, acabar, manos, pensar, ponerse};
use crate::agente;
use crate::runtime::Evento;
use crate::state::{Mensaje, Rol, State};

/// Lo leído en esta petición y en las dos de antes: lo que ya salió también vale.
const PETICIONES: usize = 3;
/// Lo que se espera antes de enseñarla.
const UN_MOMENTO: Duration = Duration::from_secs(3);

/// Apagado hasta medir si hace falta: razonando, el modelo se comprueba solo, y otra pregunta detrás alarga cada respuesta. Se enciende con
/// `UNDALOAD_REPASO`.
fn se_repasa() -> bool {
    std::env::var_os("UNDALOAD_REPASO").is_some()
}

/// Lo que está escribiendo sale de datos: se enseña entero y mirado, y no letra a letra.
pub(super) fn se_calla(s: &State) -> bool {
    let va = s.directo.va.as_ref();
    se_repasa() && va.is_some_and(|v| v.con_datos && !v.repasada) && ha_mirado_fuera(s)
}

/// ¿Ha preguntado en esta petición por alguna obra, o en internet? Lo que hay en su Biblioteca o en su Mac no se comprueba así.
fn ha_mirado_fuera(s: &State) -> bool {
    const FUERA: [&str; 6] = [
        "buscar",
        "ver_mas",
        "ensenar",
        "averiguar",
        "buscar_en_internet",
        "leer_pagina_web",
    ];
    let desde_que_lo_pidio = s.directo.dichos.iter().rev();
    let mut suyos = desde_que_lo_pidio.take_while(|d| !matches!(d, Dicho::Persona(_)));
    suyos.any(|d| {
        matches!(d, Dicho::Asistente { llamadas, .. }
            if llamadas.iter().any(|l| FUERA.contains(&l.nombre.as_str())))
    })
}

/// ¿Hay que comprobar esa respuesta antes de enseñarla?
pub(super) fn hace_falta(s: &State, dice: &str) -> bool {
    se_calla(s) && sostiene::hay_que_mirar(dice)
}

/// La manda a comprobar. Mientras, se lee que lo está haciendo.
pub(super) fn comprobar(s: &mut State, dice: String) {
    let leido = lo_leido(s);
    let Some(cerebro) = agente::cerebro(s) else {
        return ensenar(s, dice);
    };
    let (vez, buzon) = (s.directo.vez, s.entorno.buzon());
    let hilo = s.entorno.lanzar_cortable(async move {
        let avisar = |n: Noticia| buzon.enviar(Evento::Directo(vez, Box::new(n)));
        let mira = sostiene::repasar(&cerebro, &leido, &dice);
        // Si tarda o no contesta se queda como está: esto solo quita, y no puede estropear una respuesta.
        let fin = tokio::time::timeout(UN_MOMENTO, mira).await;
        let sueltas = fin.ok().and_then(Result::ok).unwrap_or_default();
        avisar(Noticia::Comprobada(dice, sueltas));
    });
    if let Some(va) = &mut s.directo.va {
        va.dice = t!("Compruebo los datos").to_owned();
        va.hilo = Some(hilo);
    }
}

fn ensenar(s: &mut State, dice: String) {
    s.mensajes.push(Mensaje::nuevo(Rol::Asistente, dice));
    acabar(s, None);
}

/// Se ha mirado a tiempo: se enseña, o la escribe otra vez sin que se haya visto.
pub(super) fn comprobada(s: &mut State, dice: String, sueltas: &[Suelta]) {
    if sueltas.is_empty() {
        return ensenar(s, dice);
    }
    s.directo.dichos.push(Dicho::App(format!(
        "They have not seen your last answer yet, and this in it does not come from anything you have read:\n{}\nLook it up if you can, and write the whole answer again without it, or saying that you do not know that. Do not mention this.",
        las_que_son(sueltas)
    )));
    if let Some(va) = &mut s.directo.va {
        va.repasada = true;
        va.dice.clear();
        // Lo que diga mientras lo mira no es la respuesta.
        va.ha_dicho = true;
    }
    pensar(s);
}

/// Escribió otra cosa antes de que se le contestara lo primero, y ya se le ha contestado lo segundo. No hace falta preguntarle a nadie si falta
/// algo: consta. Se le enseña lo que quedó y lo que se ha hecho, y sigue. Dice si ha vuelto a ello.
pub(super) fn volver_a_lo_de_antes(s: &mut State, pregunta: usize) -> bool {
    let antes = std::mem::take(&mut s.directo.a_medias);
    // Si espera un permiso, o una herramienta sigue con ello, no se ha perdido: ya se le contará cuando acabe.
    let sigue = agente::espera_permiso(s) || !s.directo.haciendo.is_empty();
    if antes.is_empty() || sigue {
        return false;
    }
    let dichas = antes.iter().map(|a| format!("- \"{a}\""));
    let dichas = dichas.collect::<Vec<_>>().join("\n");
    let hecho = match &s.directo.hecho[..] {
        [] => "nothing".to_owned(),
        algo => algo.join(", "),
    };
    s.directo.dichos.push(Dicho::App(format!(
        "You have answered the last thing they wrote. Before it they had asked for this, and they wrote again before you had finished:\n{dichas}\nDone by the tools since they wrote the last one: {hecho}. Unless they have called it off, or it is already done or answered above, take it up now and finish it, and then tell them in one or two sentences. If it is settled, write nothing."
    )));
    ponerse(s, pregunta);
    if let Some(va) = &mut s.directo.va {
        va.ha_dicho = true;
        va.seguida = true;
        va.avisado = true;
        va.retoma = antes;
    }
    pensar(s);
    true
}

/// El turno se ha acabado en una promesa: sigue y la cumple, o dice que no puede.
pub(super) fn en_el_aire(s: &mut State, vez: u64, dice: &str, frases: &[String]) {
    let frases = frases.iter().map(|f| format!("- \"{f}\""));
    let frases = frases.collect::<Vec<_>>().join("\n");
    let pide = format!(
        "Your turn ended and this is left hanging, because you said it and none of your tools has done or begun it, or because they asked and you have not answered:\n{frases}\nIf they asked for it, do it now with your tools, only that, and then say in one or two sentences what came of it, from what the tools return. What they gave back as DONE or STARTED is so: never say otherwise. If you have no tool for it, or they had not asked for it, say plainly that it is not done, and what you can do. Do not promise it again."
    );
    ponerse_otra_vez(s, vez, dice, pide);
}

/// Vuelve a pensar en lo que ya ha contestado, si ella no ha escrito otra cosa.
fn ponerse_otra_vez(s: &mut State, vez: u64, dice: &str, pide: String) {
    let sigue = vez == s.directo.vez
        && s.directo.va.is_none()
        && s.mensajes.last().is_some_and(|m| m.texto == dice);
    let pregunta = s.mensajes.iter().rposition(|m| m.rol == Rol::Usuario);
    let (Some(pregunta), true) = (pregunta, sigue) else {
        return;
    };
    s.directo.dichos.push(Dicho::App(pide));
    ponerse(s, pregunta);
    if let Some(va) = &mut s.directo.va {
        va.ha_dicho = true;
        va.seguida = true;
        // Si mirándolo otra vez estaba bien, no hay nada que decir.
        va.avisado = true;
    }
    pensar(s);
}

/// Con el turno acabado: ¿ha dicho que hacía algo que nadie ha hecho? Se le enseña a quien lo comprueba qué se ha llamado y qué ha salido.
/// La respuesta ya está a la vista, así que no hace esperar a nadie. Con algún recibo en este turno no se pregunta: lo que ha pasado consta, y
/// ponerlo en duda es lo que no puede hacer.
pub(super) fn mirar_lo_que_deja_en_el_aire(s: &mut State, pregunta: usize, con_recibo: bool) {
    let mut persona = std::mem::take(&mut s.directo.a_medias);
    let algo = con_recibo || !s.directo.hecho.is_empty() || !s.directo.haciendo.is_empty();
    if algo && persona.is_empty() {
        return;
    }
    let suya = |m: &&Mensaje| {
        m.rol == Rol::Asistente && m.para_bajar.is_none() && !m.texto.trim().is_empty()
    };
    let Some(dice) = s.mensajes.last().filter(suya).map(|m| m.texto.clone()) else {
        return;
    };
    if !se_repasa() {
        return;
    }
    let Some(cerebro) = agente::cerebro(s) else {
        return;
    };
    // Las que se quedaron a medias al escribir ella otra cosa también cuentan.
    persona.push(s.mensajes[pregunta].texto.clone());
    let persona = persona.join("\n");
    let hecho = lo_del_turno(s);
    let (vez, buzon) = (s.directo.vez, s.entorno.buzon());
    s.entorno.lanzar(async move {
        let frases = sostiene::en_el_aire(&cerebro, &persona, &hecho, &dice).await;
        let frases = frases.unwrap_or_default();
        if !frases.is_empty() {
            let noticia = Noticia::EnElAire(dice, frases);
            buzon.enviar(Evento::Directo(vez, Box::new(noticia)));
        }
    });
}

/// Lo que se ha llamado en esta petición, con lo que ha devuelto cada una, lo que ha cambiado y lo que sigue en marcha.
fn lo_del_turno(s: &mut State) -> String {
    const CABE: usize = 300;
    let corto = |t: &str| t.chars().take(CABE).collect::<String>();
    let dichos = &s.directo.dichos;
    let persona = dichos.iter().rposition(|d| matches!(d, Dicho::Persona(_)));
    let mut van = Vec::new();
    for d in &dichos[persona.unwrap_or_default()..] {
        match d {
            Dicho::Asistente { llamadas, .. } => van.extend(llamadas.iter().map(|l| {
                let con = corto(&l.argumentos);
                format!("{} called {} {con}", l.id, l.nombre)
            })),
            Dicho::Vuelta { id, texto } => van.push(format!("{id} returned: {}", corto(texto))),
            Dicho::Persona(_) | Dicho::Pensado(_) | Dicho::App(_) => {}
        }
    }
    if van.is_empty() {
        van.push("It has called no tool.".to_owned());
    }
    let algo = |v: Vec<String>| match &v[..] {
        [] => "nothing".to_owned(),
        v => v.join(", "),
    };
    let sigue = s.directo.haciendo.iter().map(|(id, _)| id.clone());
    van.push(format!("Still going: {}.", algo(sigue.collect())));
    van.push(format!("Changed: {}.", algo(s.directo.hecho.clone())));
    van.push(manos::lo_que_hay_en_descargas(s));
    van.join("\n")
}

fn las_que_son(sueltas: &[Suelta]) -> String {
    let suyas = sueltas.iter().map(|x| {
        let leido = if x.read.is_empty() {
            "nothing"
        } else {
            &x.read
        };
        format!("- \"{}\" (what you read about it: {leido})", x.says)
    });
    suyas.collect::<Vec<_>>().join("\n")
}

fn lo_leido(s: &State) -> String {
    let dichos = &s.directo.dichos;
    let personas = dichos.iter().enumerate().rev();
    let personas = personas.filter(|(_, d)| matches!(d, Dicho::Persona(_)));
    let desde = personas.take(PETICIONES).last().map_or(0, |(i, _)| i);
    // Lo que se contó de la app va delante de su frase.
    let leido = dichos[desde.saturating_sub(1)..].iter();
    let leido = leido.filter_map(|d| match d {
        Dicho::Vuelta { texto, .. } | Dicho::App(texto) => Some(format!("{texto}\n")),
        Dicho::Persona(_) | Dicho::Pensado(_) | Dicho::Asistente { .. } => None,
    });
    leido.collect()
}
