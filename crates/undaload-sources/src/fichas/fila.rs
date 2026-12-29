//! Las fichas de lo que ha salido en una lista, de todas a la vez. Lo que no ha dado tiempo a mirar no es que no conste.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use super::consta::{Consta, consta};
use super::de_golpe::{self, Asi, Eleccion, Halladas};
use super::detalle::{Candidata, Cosa, Detalle, Que};
use crate::net::transport::HttpTransport;
use crate::publicacion::nombre_llano;

/// Una obra de la lista, con el título ya reconocido: nunca el nombre del archivo, que puede decir de quién es. Lo de adultos no se
/// pregunta: quien llama lo quita antes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeLaLista {
    pub titulo: String,
    /// Quien firma un libro o un disco. Sin él ni el año no se puede decir cuál es.
    pub autor: Option<String>,
    pub año: Option<u16>,
    pub cosa: Cosa,
}

/// Lo que se sabe de una.
#[derive(Clone, Debug, PartialEq)]
pub enum Sabido {
    /// Es esa. De lo que su ficha no lleve, no consta; si está a medias, no se ha podido mirar.
    Es(Arc<Detalle>),
    /// Se llaman así varias, o la que hay no es de ese año o de quien se dice: ningún dato suyo se puede dar por bueno.
    Varias(Vec<Candidata>),
    NoConsta,
    /// No han contestado, o no a tiempo.
    SinMirar,
}

type Clave = (Vec<String>, Vec<String>, Option<u16>, Cosa);

fn clave(o: &DeLaLista) -> Clave {
    let autor = o.autor.as_deref().map(nombre_llano).unwrap_or_default();
    (nombre_llano(&o.titulo), autor, o.año, o.cosa)
}

/// Lo que se va sabiendo: al cumplirse el plazo, vale lo que haya.
struct Apuntes(Mutex<HashMap<Clave, Sabido>>);

impl Apuntes {
    fn poner(&self, o: &DeLaLista, suyo: Sabido) {
        let mut todo = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        todo.insert(clave(o), suyo);
    }

    fn de(&self, o: &DeLaLista) -> Sabido {
        let todo = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        todo.get(&clave(o)).cloned().unwrap_or(Sabido::SinMirar)
    }
}

/// Lo que se espera a las que hay que mirar en otro sitio cuando de alguna ya se sabe.
const LAS_DEMAS: Duration = Duration::from_millis(2_500);

/// Las fichas de esas, en su orden. Por la misma obra se pregunta una vez.
pub async fn de_varias(
    red: &dyn HttpTransport,
    obras: &[DeLaLista],
    plazo: Duration,
) -> Vec<Sabido> {
    let apuntes = Apuntes(Mutex::default());
    let mut distintas: Vec<&DeLaLista> = Vec::new();
    for o in obras.iter().filter(|o| !nombre_llano(&o.titulo).is_empty()) {
        if !distintas.iter().any(|x| clave(x) == clave(o)) {
            distintas.push(o);
        }
    }
    // Que no dé tiempo a todo no es un fallo: lo que falte sale sin mirar.
    let _ = tokio::time::timeout(plazo, averiguar(red, &distintas, &apuntes)).await;
    obras.iter().map(|o| apuntes.de(o)).collect()
}

async fn averiguar(red: &dyn HttpTransport, obras: &[&DeLaLista], apuntes: &Apuntes) {
    if obras.is_empty() {
        return;
    }
    let titulos: Vec<(&str, Cosa)> = obras.iter().map(|o| (o.titulo.as_str(), o.cosa)).collect();
    let con_autor = obras.iter().any(|o| o.autor.is_some());
    let hay = de_golpe::buscar(red, &titulos, con_autor).await;
    let (mut suyas, mut faltan) = (Vec::new(), Vec::new());
    for (o, asi) in obras.iter().zip(&hay.de) {
        let en_otras = match o.cosa {
            Cosa::Serie => Some(Que::Serie),
            Cosa::Pelicula => Some(Que::Pelicula),
            _ => None,
        };
        // Si no ha contestado, de una serie aún puede contestar TVmaze.
        let elegida = asi
            .as_ref()
            .map(|asi| de_golpe::elegir(asi, &o.titulo, o.autor.as_deref(), o.año, o.cosa));
        match (elegida, en_otras) {
            (Some(Eleccion::Una(a)), _) => suyas.push((*o, a)),
            (Some(Eleccion::Varias(v)), _) => apuntes.poner(o, Sabido::Varias(v)),
            (_, Some(que)) => faltan.push((*o, que)),
            (Some(Eleccion::Ninguna), None) => apuntes.poner(o, Sabido::NoConsta),
            (None, None) => {}
        }
    }
    let ya_hay = !suyas.is_empty();
    let las_demas = async {
        for (o, que) in faltan {
            en_otras(red, o, que, apuntes).await;
        }
    };
    tokio::join!(enteras(red, &hay, suyas, apuntes), async {
        // Un título que quizá no exista no hace esperar a las que ya están.
        if ya_hay {
            let _ = tokio::time::timeout(LAS_DEMAS, las_demas).await;
        } else {
            las_demas.await;
        }
    });
}

/// Lo que se ha encontrado, con su ficha entera. Mientras llega vale lo que ya se sabe.
async fn enteras(
    red: &dyn HttpTransport,
    hay: &Halladas,
    suyas: Vec<(&DeLaLista, Asi)>,
    apuntes: &Apuntes,
) {
    if suyas.is_empty() {
        return;
    }
    for (o, a) in &suyas {
        apuntes.poner(o, Sabido::Es(Arc::new(a.por_ahora())));
    }
    let pedidas = suyas.iter().map(|(o, a)| (a, o.cosa)).collect();
    let todas = de_golpe::enteras(red, hay, pedidas).await;
    for ((o, _), d) in suyas.iter().zip(todas) {
        if let Some(d) = d {
            apuntes.poner(o, Sabido::Es(Arc::new(d)));
        }
    }
}

/// Una película o una serie que no ha salido con las demás: antes de decir que no consta se mira en otras fichas.
async fn en_otras(red: &dyn HttpTransport, o: &DeLaLista, que: Que, apuntes: &Apuntes) {
    let suyo = match consta(red, &o.titulo, None, o.año, que).await {
        // Una ficha sin año no dice que sea la de ese.
        Ok(Consta::Es(d)) if o.año.is_some() && d.año.is_none() => {
            Sabido::Varias(vec![Candidata {
                id: d.id,
                nombre: d.nombre,
                dato: d.que_es,
                año: None,
            }])
        }
        Ok(Consta::Es(d)) => Sabido::Es(Arc::from(d)),
        Ok(Consta::Varias(v)) => Sabido::Varias(v),
        Ok(Consta::NoConsta(_)) => Sabido::NoConsta,
        Err(_) => return,
    };
    apuntes.poner(o, suyo);
}

#[cfg(test)]
mod tests;
