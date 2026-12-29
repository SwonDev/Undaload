//! Lo que se le da a una extensión. Lo reservado, lo de adultos y lo que se pidió en privado se quita aquí, antes de que
//! llegue a ninguna; y de lo demás solo se prepara lo que su ficha declara.

use std::collections::HashMap;
use std::path::Path;

use undaload_engines::engine::EstadoDescarga;
use undaload_extensiones::trato::{Descarga, Dia, Disco, Entrada, Suya};
use undaload_extensiones::{Ficha, Lee};
use undaload_sistema::calendario;

use crate::biblioteca::{Clase, Lectura};
use crate::candado;
use crate::state::{Fila, State};

const UN_DIA: i64 = 86_400;
/// Los días de «compartido».
const DIAS: i64 = 30;
/// Lo más nuevo de la Biblioteca, hasta aquí: el proceso tiene un tope de memoria.
const DE_LA_BIBLIOTECA: usize = 5_000;
const DESCARGAS: usize = 2_000;
/// Desde aquí se da por vista: lo que queda son los créditos.
const VISTA: f32 = 0.95;

/// «2026-12-27T13:05», en la hora de aquí.
fn cuando(unix: i64) -> String {
    let aqui = calendario::en_la_hora_de_aqui(unix);
    let (año, mes, dia) = calendario::fecha(aqui.div_euclid(UN_DIA));
    let minutos = aqui.rem_euclid(UN_DIA) / 60;
    format!(
        "{año}-{mes:02}-{dia:02}T{:02}:{:02}",
        minutos / 60,
        minutos % 60
    )
}

/// Todo lo que esa ficha puede ver ahora, sin la fila ni el suceso.
pub(super) fn entrada(s: &State, ficha: &Ficha) -> Entrada {
    let ahora = cuando(crate::consultor::ahora());
    let (hoy, hora) = ahora.split_once('T').unwrap_or((&ahora, ""));
    let lee = |que| ficha.lee.contains(&que);
    Entrada {
        hoy: hoy.to_owned(),
        hora: hora.to_owned(),
        descargas: lee(Lee::Descargas).then(|| filas(s)),
        biblioteca: lee(Lee::Biblioteca).then(|| biblioteca(s)),
        compartido: lee(Lee::Compartido).then(|| compartido(s)),
        disco: lee(Lee::Disco).then(|| {
            let (libre, total) = s.disco.unwrap_or_default();
            Disco { libre, total }
        }),
        ..Entrada::default()
    }
}

/// ¿Puede saber de esta?
fn a_la_vista(s: &State, f: &Fila) -> bool {
    !candado::es_de_adultos(s, f) && !s.fuera.es_privada(&f.id)
}

pub(super) fn filas(s: &State) -> Vec<Descarga> {
    let filas = s.filas_hechas();
    let suyas = filas.iter().filter(|f| a_la_vista(s, f));
    suyas.take(DESCARGAS).map(|f| una(s, f)).collect()
}

pub(super) fn de_la_fila(s: &State, id: &str) -> Option<Descarga> {
    let filas = s.filas_hechas();
    let f = filas.iter().find(|f| f.id == id)?;
    a_la_vista(s, f).then(|| una(s, f))
}

fn una(s: &State, f: &Fila) -> Descarga {
    let en_casa = s.biblioteca.de_descarga(&f.id);
    let terminada = f.terminada();
    let anadida = en_casa.map_or(0, |x| x.e.anadido);
    Descarga {
        id: f.id.clone(),
        nombre: f.titulo(),
        clase: palabra(en_casa.map_or_else(|| por_su_nombre(f), |x| x.l.clase)).to_owned(),
        estado: estado(f).to_owned(),
        progreso: if terminada { 100.0 } else { f.progreso },
        tamano: f.tamano,
        velocidad: f.velocidad.unwrap_or(0),
        subida: f.subida.unwrap_or(0),
        subido: f.subido.unwrap_or(0),
        pares: f.pares,
        restante: f.restante,
        anadida: if anadida > 0 {
            cuando(anadida)
        } else {
            String::new()
        },
        acabada: (terminada && anadida > 0).then(|| cuando(anadida)),
    }
}

fn estado(f: &Fila) -> &'static str {
    match f.estado {
        _ if f.terminada() && f.subida.is_some_and(|n| n > 0) => "compartiendo",
        _ if f.terminada() => "terminada",
        EstadoDescarga::Descargando => "bajando",
        EstadoDescarga::EnCola => "en_cola",
        EstadoDescarga::Pausada => "en_pausa",
        EstadoDescarga::Error => "fallo",
        EstadoDescarga::Completada => "terminada",
    }
}

fn por_su_nombre(f: &Fila) -> Clase {
    Lectura::de(Path::new(&f.nombre), false, &[]).clase
}

fn palabra(c: Clase) -> &'static str {
    match c {
        Clase::Peliculas => "pelicula",
        Clase::Series => "serie",
        Clase::Videos => "video",
        Clase::Musica => "musica",
        Clase::Comics | Clase::Libros => "libro",
        Clase::Juegos => "juego",
        Clase::Programas | Clase::Android => "programa",
        Clase::Imagenes | Clase::Modelos | Clase::Documentos | Clase::Recursos | Clase::Otros => {
            "otro"
        }
    }
}

fn biblioteca(s: &State) -> Vec<Suya> {
    let mut suyas: Vec<_> = s
        .biblioteca
        .fichas
        .iter()
        .filter(|f| f.e.tirado == 0 && !f.e.falta && !f.adulta && !f.e.privado)
        .collect();
    suyas.sort_by_key(|f| std::cmp::Reverse(f.e.anadido));
    suyas.truncate(DE_LA_BIBLIOTECA);
    let una = |f: &std::sync::Arc<crate::biblioteca::Ficha>| Suya {
        id: format!("b{}", f.e.id),
        nombre: f.l.titulo.clone(),
        clase: palabra(f.l.clase).to_owned(),
        tamano: Some(f.e.tamano),
        anadida: cuando(f.e.anadido),
        vista: crate::biblioteca::avance(s, f).is_some_and(|a| a >= VISTA),
    };
    suyas.into_iter().map(una).collect()
}

/// Los últimos días, con sus ceros: del más antiguo a hoy.
fn compartido(s: &State) -> Vec<Dia> {
    let puntos = s.historial.as_ref().map_or(&[][..], |(puntos, _)| puntos);
    let hoy = calendario::en_la_hora_de_aqui(crate::consultor::ahora()).div_euclid(UN_DIA);
    (hoy - DIAS + 1..=hoy)
        .map(|dia| {
            let p = puntos.iter().find(|p| p.inicio == dia * UN_DIA);
            let (año, mes, d) = calendario::fecha(dia);
            Dia {
                dia: format!("{año}-{mes:02}-{d:02}"),
                subido: p.map_or(0, |p| p.subido),
                bajado: p.map_or(0, |p| p.bajado),
            }
        })
        .collect()
}

/// Cómo está una descarga, para saber si le ha pasado algo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Como {
    Espera,
    Baja,
    /// Baja, y lleva un rato sin nadie que la tenga.
    Atascada,
    Terminada,
    Falla,
}

impl Como {
    /// Lo que le ha pasado, si antes estaba así. De una que no estaba solo cuenta que empiece.
    pub(super) fn suceso(self, antes: Option<Self>) -> Option<&'static str> {
        if antes == Some(self) {
            return None;
        }
        match (self, antes) {
            (Self::Baja, None | Some(Self::Espera | Self::Falla)) => Some("empieza"),
            (Self::Terminada, Some(_)) => Some("termina"),
            (Self::Falla, Some(_)) => Some("falla"),
            (Self::Atascada, Some(_)) => Some("atascada"),
            _ => None,
        }
    }
}

pub(super) fn como_estan(s: &State) -> HashMap<String, Como> {
    let como = |f: &Fila| match f.estado {
        _ if f.terminada() => Como::Terminada,
        EstadoDescarga::Error => Como::Falla,
        EstadoDescarga::Descargando if crate::avisos::esta_atascada(s, &f.id) => Como::Atascada,
        EstadoDescarga::Descargando => Como::Baja,
        _ => Como::Espera,
    };
    let filas = s.filas_hechas();
    let suyas = filas.iter().filter(|f| a_la_vista(s, f));
    suyas.map(|f| (f.id.clone(), como(f))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_cuenta_lo_que_cambia() {
        use Como::{Atascada, Baja, Espera, Falla, Terminada};
        for (antes, ahora, que) in [
            (None, Baja, Some("empieza")),
            (Some(Espera), Baja, Some("empieza")),
            (Some(Falla), Baja, Some("empieza")),
            (Some(Baja), Terminada, Some("termina")),
            (Some(Baja), Falla, Some("falla")),
            (Some(Baja), Atascada, Some("atascada")),
            // Vuelve a ir: no es que empiece.
            (Some(Atascada), Baja, None),
            (Some(Baja), Espera, None),
            (Some(Terminada), Terminada, None),
            // Al abrir la app llegan todas a la vez, ya terminadas.
            (None, Terminada, None),
            (None, Falla, None),
        ] {
            assert_eq!(ahora.suceso(antes), que, "{antes:?} → {ahora:?}");
        }
    }
}
