//! Lo que se busca sin esperar al modelo: varias cosas pedidas de una vez, y lo que se nombra cuando no contesta a tiempo. Quien
//! escribe algo siempre acaba con algo que pulsar.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use undaload_brain::assistant::SearchPlan;
use undaload_brain::descargar::{self as dice, Juntas};

use crate::dictamen::Dictamen;
use crate::runtime;
use crate::state::{Mensaje, Rol, State};

/// Lo que se espera a que el modelo enseñe algo. Con lo que tarda en llegar lo primero, son unos diez segundos.
const SIN_NADA: Duration = Duration::from_secs(8);
/// Si no hay nada que buscar, cuándo se dice que tarda, y cómo va lo que se está hablando.
const TARDA: Duration = Duration::from_secs(12);

textos! { const TARDO: &str = t!("Mi modelo tarda más de lo normal. Sigo con ello."); }

/// Lo que la app busca por su cuenta.
#[derive(Debug, Default)]
pub struct Seguidas {
    /// Lo que falta por buscar, y lo que se ha dicho de cada cosa.
    quedan: VecDeque<(SearchPlan, String)>,
    /// Lo que se ha dicho de la que se busca ahora, si es una de varias.
    trozo: Option<String>,
    /// Se está mirando si era una sola, con ese número de búsqueda.
    entera: Option<u64>,
    /// El mensaje que se atiende, y desde cuándo.
    desde: Option<(usize, Instant)>,
    /// La app ya ha buscado lo que se nombraba, y el modelo sigue con lo demás.
    adelantada: bool,
    /// La búsqueda que se lanza ahora es para descargar: a las fuentes se les espera más.
    pub(crate) con_paciencia: bool,
    /// Se ha dicho que tarda.
    avisado: bool,
}

/// Lo que se ha dicho de la que se busca ahora, si se han pedido varias de una vez.
pub(crate) fn dicho_de_esta(s: &State) -> Option<&str> {
    s.seguidas.trozo.as_deref()
}

/// Hay cosas pedidas que aún no se han buscado.
#[must_use]
pub fn quedan(s: &State) -> bool {
    s.seguidas.entera.is_some() || !s.seguidas.quedan.is_empty()
}

/// Empieza a atenderse ese mensaje: lo que quedara de otro ya no se busca.
pub(crate) fn otra_cosa(s: &mut State, i: usize) {
    // Se prometió seguir, y se deja por lo que ha pedido después: se dice.
    if s.seguidas.avisado
        && let Some(j) = s.mensajes.iter().rposition(es_el_aviso)
        && let Some(m) = s.mensajes.get_mut(j)
    {
        t!("Esto lo dejé sin hacer, para ir con lo que me pediste después.")
            .clone_into(&mut m.texto);
        m.tarda = false;
    }
    s.seguidas = Seguidas {
        desde: Some((i, Instant::now())),
        ..Seguidas::default()
    };
}

/// Ha dicho que se deje.
pub(crate) fn dejar(s: &mut State) {
    s.seguidas = Seguidas::default();
}

/// Lo que se entiende entero sin modelo se busca ya. Dice si lo ha hecho.
pub(crate) fn atender(s: &mut State, i: usize) -> bool {
    let juntas = dice::cada_una(&s.mensajes[i].texto);
    if juntas.cosas.is_empty() || !juntas.todas || dice::es_de_la_pagina(&s.mensajes[i].texto) {
        return false;
    }
    buscar(s, i, juntas);
    true
}

fn buscar(s: &mut State, i: usize, juntas: Juntas) {
    s.preguntado = runtime::preparar_pregunta(s, i).preguntado;
    s.pensando = false;
    // También si es una sola: lo que se ha dicho puede no ser lo último, o llevar algo más detrás.
    let varias =
        juntas.cosas.len() > 1 || juntas.cosas.iter().any(|(_, d)| *d != s.mensajes[i].texto);
    s.seguidas.quedan = juntas.cosas.into();
    match juntas.quiza_una {
        Some(una) => {
            runtime::buscar_lo_pedido(s, una);
            s.seguidas.entera = s.busqueda.as_ref().map(|b| b.id);
        }
        None => la_siguiente(s, varias),
    }
}

fn la_siguiente(s: &mut State, varias: bool) {
    let Some((plan, dicho)) = s.seguidas.quedan.pop_front() else {
        return;
    };
    s.seguidas.trozo = varias.then_some(dicho);
    runtime::buscar_lo_pedido(s, plan);
}

/// Se mira antes de decidir con lo que ha llegado. Dice si ha cambiado algo.
pub(crate) fn latir(s: &mut State) -> bool {
    era_una(s) || sigue(s) || no_contesta(s)
}

/// ¿Era una sola, como «Rick y Morty»? Si nada se llama así, son varias.
fn era_una(s: &mut State) -> bool {
    let Some(b) = s
        .busqueda
        .as_ref()
        .filter(|b| Some(b.id) == s.seguidas.entera)
    else {
        return false;
    };
    let nombre = b.texto.clone();
    if crate::hallado::hay_con_ese_nombre(s, &nombre) || b.ficha.is_some() {
        (s.seguidas.entera, s.seguidas.quedan) = (None, VecDeque::new());
        return false;
    }
    let decidido = b
        .dictamen
        .as_ref()
        .is_some_and(|d| !matches!(d, Dictamen::Es { .. }));
    if !(b.no_consta && s.lista_al_dia() || b.pendientes() == 0 || b.esperada || decidido) {
        return false;
    }
    let id = b.id;
    s.seguidas.entera = None;
    // Aún no ha enseñado nada: en su sitio va la primera.
    if s.mensajes.last().is_some_and(|m| m.busqueda == Some(id)) {
        s.mensajes.truncate(s.mensajes.len() - 1);
    }
    la_siguiente(s, true);
    true
}

/// Decidida una, se busca la siguiente.
fn sigue(s: &mut State) -> bool {
    if s.seguidas.quedan.is_empty() || s.seguidas.entera.is_some() {
        return false;
    }
    if s.busqueda.as_ref().is_some_and(|b| b.dictamen.is_none()) {
        return false;
    }
    la_siguiente(s, true);
    true
}

/// La app ya ha buscado lo que se nombraba en lo último que se ha escrito.
pub(crate) fn adelantada(s: &State) -> bool {
    s.seguidas.adelantada
}

/// Lleva un rato sin enseñar nada: se busca lo que ha nombrado. Si pedía algo más, el modelo sigue con ello.
fn no_contesta(s: &mut State) -> bool {
    let Some((i, desde)) = s.seguidas.desde else {
        return false;
    };
    let trabaja = s.pensando || crate::agente::trabaja_sin_esperar(s);
    if !trabaja {
        return quitar_el_aviso(s);
    }
    if desde.elapsed() < SIN_NADA || s.hueco.hace_sitio() || s.hueco.esperando() {
        return false;
    }
    let hablado = s
        .mensajes
        .iter()
        .skip(i + 1)
        .filter(|m| m.rol != Rol::Usuario);
    if s.seguidas.adelantada || hablado.clone().any(|m| ensena(m) || m.busqueda.is_some()) {
        return false;
    }
    let dicho = s
        .mensajes
        .get(i)
        .map(|m| m.texto.clone())
        .unwrap_or_default();
    let juntas = dice::lo_que_nombra(&dicho);
    let en_la_pagina = dice::es_de_la_pagina(&dicho) || crate::agente::esta_en_una_pagina(s);
    if juntas.cosas.is_empty() || !dice::pide_algo_con_nombre(&dicho) || en_la_pagina {
        return avisar_de_que_tarda(s, i, desde);
    }
    if juntas.todas {
        s.seguidas.desde = None;
        return en_su_lugar(s, i);
    }
    s.seguidas.adelantada = true;
    let Some((plan, _)) = juntas.cosas.into_iter().next() else {
        return false;
    };
    // Con una tarea en marcha, las tarjetas salen en su respuesta.
    if !crate::hallado::adelantar(s, &plan) {
        let pensaba = s.pensando;
        s.preguntado = runtime::preparar_pregunta(s, i).preguntado;
        runtime::buscar_lo_pedido(s, plan);
        s.pensando = pensaba;
    }
    true
}

/// No ha pedido nada que se pueda buscar: se le dice que tarda, una vez, y se sigue esperando.
pub(crate) fn avisar_de_que_tarda(s: &mut State, i: usize, desde: Instant) -> bool {
    let con_pasos = crate::agente::ha_dado_pasos(s);
    if s.seguidas.avisado || con_pasos || desde.elapsed() < TARDA {
        return false;
    }
    s.seguidas.avisado = true;
    if s.mensajes.len() > i + 1 && s.mensajes.last().is_some_and(|m| m.agente.is_none()) {
        return false;
    }
    // Mientras tanto se dice lo que la app sí sabe de aquello de lo que se habla.
    let texto = match crate::turno::como_va_eso(s, i) {
        Some(va) => format!("{} {va}", *TARDO),
        None => (*TARDO).to_owned(),
    };
    s.mensajes.push(Mensaje {
        eco: crate::hallado::eco(),
        tarda: true,
        ..Mensaje::nuevo(Rol::Asistente, texto)
    });
    true
}

/// ¿Es el que dice que tarda, o que espera su turno?
pub(crate) fn es_el_aviso(m: &Mensaje) -> bool {
    m.tarda && m.busqueda.is_none()
}

/// Dice por qué tarda, en el mismo aviso: uno solo, y siempre abajo.
pub(crate) fn poner_el_aviso(s: &mut State, texto: String) {
    let puesto = s.mensajes.iter().rposition(es_el_aviso);
    if let Some(j) = puesto.filter(|j| s.seguidas.avisado && j + 1 == s.mensajes.len()) {
        if s.mensajes[j].texto != texto {
            s.mensajes[j].texto = texto;
            s.mensajes.tocar(j);
        }
        return;
    }
    quitar_el_aviso(s);
    s.seguidas.avisado = true;
    s.mensajes.push(Mensaje {
        eco: crate::hallado::eco(),
        tarda: true,
        ..Mensaje::nuevo(Rol::Asistente, texto)
    });
}

/// Ya ha contestado: el aviso sobra.
pub(crate) fn quitar_el_aviso(s: &mut State) -> bool {
    if !std::mem::take(&mut s.seguidas.avisado) {
        return false;
    }
    let Some(j) = s.mensajes.iter().rposition(es_el_aviso) else {
        return false;
    };
    if j + 1 == s.mensajes.len() {
        s.mensajes.truncate(j);
    } else if let Some(m) = s.mensajes.get_mut(j) {
        t!("He tardado más de lo normal.").clone_into(&mut m.texto);
        m.tarda = false;
    }
    true
}

fn ensena(m: &Mensaje) -> bool {
    crate::hallado::tiene_algo(m) || m.encargo.is_some() || m.propuesta.is_some()
}

/// El modelo no puede con ello, o no llega: se busca lo que ese mensaje nombra. Dice si nombraba algo.
pub(crate) fn en_su_lugar(s: &mut State, i: usize) -> bool {
    let Some(m) = s.mensajes.get(i).filter(|m| m.rol == Rol::Usuario) else {
        return false;
    };
    let dicho = m.texto.clone();
    if s.mensajes[i + 1..].iter().any(|m| m.rol == Rol::Usuario) {
        return false;
    }
    buscar_lo_nombrado(s, i, &dicho)
}

/// Busca lo que nombra `dicho`, y de lo demás dice que está sin hacer. Dice si nombraba algo.
pub(crate) fn buscar_lo_nombrado(s: &mut State, i: usize, dicho: &str) -> bool {
    let juntas = dice::lo_que_nombra(dicho);
    if juntas.cosas.is_empty() || dice::es_de_la_pagina(dicho) {
        return false;
    }
    let todas = juntas.todas;
    crate::agente::soltar_la_de_ahora(s);
    crate::hueco::dejar(s);
    if !todas {
        s.mensajes.push(Mensaje {
            eco: crate::hallado::eco(),
            ..Mensaje::nuevo(
                Rol::Asistente,
                t!("No he llegado a entenderlo todo. Busco lo que has nombrado; lo demás está sin hacer."),
            )
        });
    }
    buscar(s, i, juntas);
    true
}

#[cfg(test)]
mod pruebas;
