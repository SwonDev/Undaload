//! De qué se habla: lo último que la persona ha nombrado, visto o descargado en esta conversación. «La», «esa» y «lo» son eso, y
//! nada más. Que solo haya una descarga en la lista no la convierte en esa.

use crate::dictamen::Dictamen;
use crate::hallado::{self, ParaBajar};
use crate::state::{Fila, Mensaje, Rol, State};

/// Más atrás ya no se habla de ello.
const CERCA: usize = 40;

/// De lo que se habla, y cómo está. Los números son el mensaje del que sale.
#[derive(Debug, PartialEq)]
pub(super) enum Tema {
    /// Está en Descargas.
    Descargas(Vec<Fila>),
    /// Se ha pedido y aún no está en la lista.
    Prepara(usize),
    /// Se descargó, o se iba a descargar, y ya no está.
    Quitada(usize),
    /// Se está buscando.
    Buscando(usize),
    /// Se ha buscado y no ha salido.
    NoEsta(usize),
    /// Se ha enseñado, y no se ha descargado.
    Ensenada(usize),
}

/// De qué se habla justo antes de ese mensaje. Nada, si en la conversación no se ha hablado de ninguna.
pub(super) fn de_que_se_habla(s: &State, i: usize) -> Option<Tema> {
    let filas = crate::candado::filas(s);
    let suyos = (0..i)
        .rev()
        .filter(|n| s.mensajes[*n].rol == Rol::Asistente);
    suyos.take(CERCA).find_map(|n| de_un_mensaje(s, n, &filas))
}

fn de_un_mensaje(s: &State, n: usize, filas: &[Fila]) -> Option<Tema> {
    let m = &s.mensajes[n];
    let con_id = |id: &String| filas.iter().find(|f| f.id == *id).cloned();
    let con_clave = |clave: &String| s.bajados.get(clave).and_then(con_id);
    match &m.para_bajar {
        Some(ParaBajar::Bajadas(claves)) => {
            let mut suyas: Vec<Fila> = claves.iter().filter_map(con_clave).collect();
            // Pedida otra vez, puede haberse quedado con la que ya estaba, con otro número: se la reconoce por lo que es.
            if suyas.is_empty() {
                let de_estas = m.resultados.iter().filter(|r| claves.contains(&r.clave()));
                suyas = de_estas.filter_map(|r| s.descarga_de(r)).collect();
            }
            return Some(if !suyas.is_empty() {
                Tema::Descargas(suyas)
            } else if claves.iter().any(|c| {
                s.altas.contains_key(c)
                    || s.bajados
                        .get(c)
                        .is_some_and(|id| s.recien_pedidas.contains(id))
            }) {
                Tema::Prepara(n)
            } else {
                Tema::Quitada(n)
            });
        }
        Some(ParaBajar::Suyas(ids)) => {
            let suyas: Vec<Fila> = ids.iter().filter_map(con_id).collect();
            return Some(if suyas.is_empty() {
                Tema::Quitada(n)
            } else {
                Tema::Descargas(suyas)
            });
        }
        Some(ParaBajar::Borradas(..)) => return Some(Tema::Quitada(n)),
        _ => {}
    }
    let de_encargo = s
        .encargos
        .iter()
        .filter(|e| Some(e.id) == m.encargo)
        .chain(crate::agente::sus_encargos(s, m));
    let mut suyas: Vec<Fila> = de_encargo
        .flat_map(|e| &e.pasos)
        .filter_map(|p| con_id(&p.id))
        .collect();
    if suyas.is_empty() {
        let copias = m.entera.iter().flat_map(|o| &o.copias);
        suyas = m
            .resultados
            .iter()
            .chain(copias)
            .filter_map(|r| s.descarga_de(r))
            .collect();
    }
    let mut vistas: Vec<String> = Vec::new();
    suyas.retain(|f| {
        let nueva = !vistas.contains(&f.id);
        vistas.push(f.id.clone());
        nueva
    });
    if !suyas.is_empty() {
        return Some(Tema::Descargas(suyas));
    }
    let suya = s.busqueda.as_ref().filter(|b| Some(b.id) == m.busqueda);
    let buscando = suya.is_some_and(|b| b.dictamen.is_none());
    // Lo que va llegando se ve, y aún no es la que ha pedido.
    if suya.is_some_and(|b| b.se_descarga) && buscando {
        return Some(Tema::Buscando(n));
    }
    let no_esta = |m: &Mensaje| {
        m.veredicto
            .as_deref()
            .is_some_and(|v| matches!(v.dictamen, Dictamen::NoEsta { .. }))
    };
    // Lo que ha pensado el modelo para lo que ha pedido: mientras se busca, y si no ha salido, se habla de eso y de nada más.
    let pensado = m.consejo.as_ref().filter(|c| !c.pensados.is_empty());
    if let Some(c) = pensado.filter(|c| c.halladas.is_empty()) {
        return Some(if c.mirando {
            Tema::Buscando(n)
        } else {
            Tema::NoEsta(n)
        });
    }
    if m.parecidas || no_esta(m) {
        return Some(Tema::NoEsta(n));
    }
    if hallado::tiene_algo(m) {
        return Some(Tema::Ensenada(n));
    }
    buscando.then_some(Tema::Buscando(n))
}

/// Cómo se llama aquello de lo que habla ese mensaje: el de su tarjeta, el que cita o lo que se buscaba.
pub(super) fn su_nombre(s: &State, n: usize) -> String {
    let m = &s.mensajes[n];
    let puestas = hallado::los_de(s, n);
    if !puestas.is_empty() {
        return puestas;
    }
    let buscado = m.consulta.clone().or_else(|| {
        let b = s.busqueda.as_ref().filter(|b| Some(b.id) == m.busqueda);
        b.map(|b| b.texto.clone())
    });
    let cita = undaload_brain::salida::citas(&m.texto).into_iter().next();
    let no_salio = m.parecidas || m.veredicto.is_some();
    let nombre = if no_salio {
        buscado.or(cita)
    } else {
        cita.or(buscado)
    };
    nombre.map_or_else(|| t!("Eso").to_owned(), |n| tf!("«{n}»"))
}
