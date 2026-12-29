//! Lo que la persona ya ha contestado en una tarea. Pulsado el botón, está contestado: si el modelo vuelve a pedir lo
//! mismo, aunque sea con otras palabras, contesta la app y no sale otro cuadro.

use undaload_brain::agente::Respuesta;
use undaload_brain::agente::orden::Orden;
use undaload_brain::agente::permiso::Alcance;
use undaload_brain::agente::{Dicho, Fin, Tarea};

use super::asas::Cosa;
use super::hacer::Fijada;
use super::{DePaso, tirar};
use crate::state::State;

/// Una pregunta que se le ha hecho, y qué dijo.
#[derive(Debug)]
pub(super) struct Contestada {
    trabajo: u64,
    orden: Orden,
    sobre: Vec<Cosa>,
    /// Qué, dónde, qué pasa y qué pone el botón, como lo leyó.
    leida: [String; 4],
    /// Lo que se tira, si se tira algo.
    tira: Vec<String>,
    /// Lo que salía de este Mac y lo que se había leído de otros.
    con: [Vec<String>; 2],
    /// Un sí vale para otra igual. No si se le manda algo a alguien, ni si había que elegir cuáles.
    el_si_vale: bool,
    si: Option<bool>,
    /// Cuántos pasos llevaba al contestar: el siguiente es el suyo.
    pasos: usize,
}

impl Contestada {
    fn de(s: &State, trabajo: u64, f: &Fijada, sale: &[String], leido: &[String]) -> Self {
        let t = &f.tarjeta;
        let leida = [&t.que, &t.donde, &t.pasa, &t.verbo.to_owned()].map(Clone::clone);
        Self {
            trabajo,
            orden: f.orden.clone(),
            sobre: f.sobre.clone(),
            leida,
            tira: tirar::nombres(s, &f.orden, &f.sobre),
            con: [sale.to_vec(), leido.to_vec()],
            el_si_vale: t.envio.is_none() && t.casillas.is_none(),
            si: None,
            pasos: 0,
        }
    }

    /// Es justo la misma: lo que se leyó, sobre qué, lo que sale y lo que se había leído antes.
    fn igual(&self, otra: &Self) -> bool {
        self.el_si_vale
            && otra.el_si_vale
            && self.orden == otra.orden
            && self.sobre == otra.sobre
            && self.leida == otra.leida
            && self.con == otra.con
    }

    /// Es lo mismo dicho de otra manera: se tira lo mismo, o el mismo botón sobre las mismas cosas.
    fn lo_mismo(&self, otra: &Self) -> bool {
        self.leida[..2] == otra.leida[..2]
            || !self.tira.is_empty() && self.tira == otra.tira
            || !self.sobre.is_empty() && self.sobre == otra.sobre && self.leida[3] == otra.leida[3]
    }
}

/// ¿Pregunta solo si sigue, sin nada que elegir ni que decir?
pub(super) fn solo_pide_un_si(texto: &str, opciones: &[String]) -> bool {
    use crate::con_un_si::{es_no, es_si};
    let elige = !opciones.is_empty() && !opciones.iter().all(|o| es_si(o) || es_no(o));
    !elige && undaload_brain::salida::solo_pide_un_si(texto)
}

/// Ya lo ha pedido, y se le pregunta si sigue: contesta la app, y no se le enseña. Si no hay manera, se acaba como si
/// no hubiera podido. Nada si la tarea ya sigue.
pub(super) fn ya_lo_ha_dicho(
    s: &mut State,
    id: u64,
    fin: Fin,
    mut tarea: Box<Tarea>,
) -> Option<(Fin, Box<Tarea>)> {
    /// Las veces que se le contesta sola.
    const VECES: u8 = 2;
    let pregunta = tarea.dichos.iter().rev().find_map(|d| match d {
        Dicho::Asistente { llamadas, .. } => {
            llamadas
                .iter()
                .find_map(|l| match Orden::leer(&l.nombre, &l.argumentos) {
                    Ok(Orden::Preguntar { texto, opciones }) => Some((texto, opciones)),
                    _ => None,
                })
        }
        _ => None,
    });
    let otra_vez = matches!(fin, Fin::Pregunta)
        && pregunta.is_some_and(|(texto, opciones)| solo_pide_un_si(&texto, &opciones));
    let Some(t) = super::trabajo(s, id).filter(|_| otra_vez) else {
        return Some((fin, tarea));
    };
    if t.insiste >= VECES {
        return Some((Fin::Atascada, tarea));
    }
    t.insiste += 1;
    tarea.ya_se_lo_ha_dicho();
    super::lanzar(s, id, tarea);
    None
}

/// Apunta que se le va a preguntar.
pub(super) fn preguntada(s: &mut State, id: u64, f: &Fijada, sale: &[String], leido: &[String]) {
    let suya = Contestada::de(s, id, f, sale, leido);
    s.agente.contestadas.push(suya);
}

/// Apunta lo que ha dicho a la que tenía delante.
pub(super) fn contestada(s: &mut State, id: u64, si: bool) {
    let suyo = s.agente.trabajos.iter().find(|t| t.id == id);
    let pasos = suyo.map_or(0, |t| t.pasos.len());
    let suyas = s.agente.contestadas.iter_mut().rev();
    let ultima = suyas.into_iter().find(|c| c.trabajo == id);
    if let Some(c) = ultima.filter(|c| c.si.is_none()) {
        (c.si, c.pasos) = (Some(si), pasos);
    }
}

/// Lo que ya dijo a eso mismo en esta tarea. Un no vale para lo mismo pedido de otra manera; un sí, solo para otra igual
/// si aquello no se llegó a hacer: hecho, otra igual es otra cosa, como deshacer dos veces.
pub(super) fn ya_dicha(
    s: &State,
    id: u64,
    f: &Fijada,
    sale: &[String],
    leido: &[String],
) -> Option<Respuesta> {
    let nueva = Contestada::de(s, id, f, sale, leido);
    let suyo = s.agente.trabajos.iter().find(|t| t.id == id);
    let se_hizo = |c: &Contestada| {
        let paso = suyo.and_then(|t| t.pasos.get(c.pasos));
        paso.is_some_and(|p| p.marcha != DePaso::Fallido)
    };
    let mut suyas = s.agente.contestadas.iter().rev();
    suyas.find_map(|c| match c.si {
        _ if c.trabajo != id => None,
        Some(true) if c.igual(&nueva) && !se_hizo(c) => Some(Respuesta::Si(Alcance::EstaVez)),
        Some(false) if c.lo_mismo(&nueva) => Some(Respuesta::No),
        _ => None,
    })
}

/// Ha vuelto a hablar en esa tarea: puede haber cambiado de idea.
pub(super) fn olvidar(s: &mut State, id: u64) {
    s.agente.contestadas.retain(|c| c.trabajo != id);
}
