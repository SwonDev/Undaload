//! Parar, seguir y borrar: se manda, y no se da por hecho hasta que lo dice el motor. «Parada» con dos bajando es mentira: si alguna no hace
//! caso se le vuelve a mandar y, si no hay manera, se dice cuál.

use std::time::{Duration, Instant};

use undaload_brain::turno::Acto;

use crate::descarga::{self, Situacion};
use crate::formato;
use crate::runtime;
use crate::state::{Fila, State};

/// Lo que tarda en llegar lo que cuenta el motor de verdad: antes de eso la lista enseña lo que se le ha mandado.
const SE_MIRA: Duration = Duration::from_millis(1500);
/// Las veces que se manda antes de decir que no ha podido.
const VECES: u32 = 4;
/// Se nombran estas.
const SE_NOMBRAN: usize = 3;

/// Algo que se ha mandado y aún no consta.
#[derive(Clone, Debug)]
pub struct EnCamino {
    /// El mensaje que lo cuenta, y lo que pone.
    mensaje: usize,
    texto: String,
    acto: Acto,
    /// De cuáles, con su nombre: la que se borra ya no lo dice.
    ids: Vec<(String, String)>,
    desde: Instant,
    veces: u32,
    /// Lo que se lee cuando consta.
    hecho: String,
}

/// Para o sigue todas esas, y da lo que se dice mientras tanto. Las que esperan su turno, delante: si no, al parar una empezaría la siguiente.
pub(super) fn mandar(s: &mut State, acto: Acto, mut suyas: Vec<Fila>) -> (String, EnCamino) {
    suyas.sort_by_key(|f| !matches!(descarga::situacion(s, f), Situacion::EnCola(_)));
    for f in &suyas {
        runtime::ordenar(s, la_orden(acto), &f.id);
    }
    let ids = con_su_nombre(s, &suyas);
    let nombres = nombrar(&ids);
    let (texto, hecho) = match (acto, ids.len()) {
        (Acto::Parar, 1) => (tf!("Paro {nombres}."), tf!("{nombres}: parada.")),
        (Acto::Parar, _) => (tf!("Paro {nombres}."), tf!("{nombres}: paradas.")),
        (_, 1) => (
            tf!("Sigo con {nombres}."),
            tf!("{nombres}: sigue descargándose."),
        ),
        _ => (
            tf!("Sigo con {nombres}."),
            tf!("{nombres}: siguen descargándose."),
        ),
    };
    let camino = EnCamino {
        mensaje: s.mensajes.len(),
        texto: texto.clone(),
        acto,
        ids,
        desde: Instant::now(),
        veces: 1,
        hecho,
    };
    (texto, camino)
}

/// Lo mismo de unas que se acaban de mandar a la Papelera o de quitar, con lo que se dirá cuando se hayan ido.
pub(super) fn de_borrar(s: &State, suyas: &[Fila], texto: &str, hecho: String) -> EnCamino {
    EnCamino {
        mensaje: s.mensajes.len(),
        texto: texto.to_owned(),
        acto: Acto::Borrar,
        ids: con_su_nombre(s, suyas),
        desde: Instant::now(),
        veces: 1,
        hecho,
    }
}

/// Lo que se puede mandar a una descarga, como lo escribe el modelo.
pub(crate) fn leer(accion: &str) -> Option<Acto> {
    Some(match accion {
        "parar" => Acto::Parar,
        "seguir" => Acto::Seguir,
        "borrar" => Acto::Borrar,
        "abrir" => Acto::Abrir,
        _ => return None,
    })
}

fn la_orden(acto: Acto) -> runtime::Orden {
    if acto == Acto::Parar {
        runtime::Orden::Pausar
    } else {
        runtime::Orden::Seguir
    }
}

/// Cada una con cómo se dice: dos copias que se llaman igual, con lo que las distingue.
fn con_su_nombre(s: &State, suyas: &[Fila]) -> Vec<(String, String)> {
    let ids = suyas.iter().map(|f| f.id.clone());
    ids.zip(super::sin_confundirlas(s, suyas)).collect()
}

fn nombrar(ids: &[(String, String)]) -> String {
    let mut nombres: Vec<String> = ids
        .iter()
        .take(SE_NOMBRAN)
        .map(|(_, n)| n.clone())
        .collect();
    if ids.len() > SE_NOMBRAN {
        nombres.push(tf!("{} más", ids.len() - SE_NOMBRAN));
    }
    formato::enumerar(&nombres.iter().map(String::as_str).collect::<Vec<_>>())
}

/// ¿Ha hecho caso? La que ha acabado de bajar entre tanto ya no hay que pararla.
fn consta(s: &State, acto: Acto, id: &str) -> bool {
    // Mientras el motor no contesta, la lista enseña lo que se le ha mandado, y no lo que hace.
    if s.adelantadas.contains_key(id) {
        return false;
    }
    let fila = s.fila_por_id(id);
    match acto {
        Acto::Borrar => fila.is_none() || s.yendose.se_fue(id),
        Acto::Parar => fila.is_none_or(|f| !descarga::se_puede_pausar(s, &f)),
        _ => fila.is_none_or(|f| !descarga::se_puede_seguir(s, &f)),
    }
}

/// ¿Falta por constar lo que cuenta ese mensaje?
pub(crate) fn falta(s: &State, mensaje: usize) -> bool {
    s.en_camino.iter().any(|o| o.mensaje == mensaje)
}

/// Mira lo que se ha mandado y ya se puede contar. Dice si ha cambiado algo.
pub(crate) fn mirar(s: &mut State) -> bool {
    if s.en_camino.is_empty() {
        return false;
    }
    let (toca, esperan): (Vec<EnCamino>, Vec<EnCamino>) = std::mem::take(&mut s.en_camino)
        .into_iter()
        .partition(|o| o.desde.elapsed() >= SE_MIRA);
    s.en_camino = esperan;
    let mut cambia = false;
    for mut o in toca {
        let (hechas, faltan): (Vec<_>, Vec<_>) = o
            .ids
            .iter()
            .cloned()
            .partition(|(id, _)| consta(s, o.acto, id));
        if !faltan.is_empty() && o.veces < VECES {
            // Lo que se borra lo lleva ya quien lo borra: solo se le espera.
            if o.acto != Acto::Borrar {
                for (id, _) in &faltan {
                    runtime::seguir_en_silencio(s, la_orden(o.acto), id);
                }
            }
            (o.veces, o.desde) = (o.veces + 1, Instant::now());
            s.en_camino.push(o);
            continue;
        }
        let dice = if faltan.is_empty() {
            o.hecho.clone()
        } else {
            let quedan = nombrar(&faltan);
            let no = match o.acto {
                Acto::Parar => tf!("No he podido parar {quedan}: sigue descargándose."),
                Acto::Borrar => tf!("No he podido quitar {quedan}: sigue en Descargas."),
                _ => tf!("No he podido seguir con {quedan}: sigue parada."),
            };
            if hechas.is_empty() || o.acto == Acto::Borrar {
                no
            } else {
                let suyas = nombrar(&hechas);
                let si = if o.acto == Acto::Parar {
                    tf!("{suyas}: ya no se descarga.")
                } else {
                    tf!("{suyas}: ya se descarga.")
                };
                format!("{si} {no}")
            }
        };
        let suyo = s.mensajes.get(o.mensaje);
        if suyo.is_some_and(|m| m.texto.contains(&o.texto)) {
            if let Some(m) = s.mensajes.get_mut(o.mensaje) {
                m.texto = m.texto.replace(&o.texto, &dice);
            }
            s.mensajes.tocar(o.mensaje);
            s.anuncios.push(dice);
            cambia = true;
        }
    }
    cambia
}
