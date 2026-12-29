//! Colecciones que ya vienen hechas: quien ordena las suyas pone delante de cada nombre su puesto y con cuáles va,
//! «027 - [Fuera del UCM] Spider-Man (2002).mkv». Se ofrecen una vez, donde se ven, en el orden de esos números.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use undaload_engines::store::Coleccion;

use super::{Clase, Ficha, Sitio, acciones};
use crate::adultos::Sale;
use crate::formato;
use crate::runtime;
use crate::state::{State, Tono};

/// Con menos no es una colección.
const POCAS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hecha {
    pub nombre: String,
    /// Los suyos, por su puesto.
    pub ids: Vec<i64>,
}

/// Las que traen los nombres de todo lo que hay. Mira cada archivo: con el índice, fuera del hilo de la ventana.
pub(super) fn todas(fichas: &[Arc<Ficha>], sale: Sale) -> Vec<Hecha> {
    let mut hay: BTreeMap<String, (String, Vec<(u32, i64)>)> = BTreeMap::new();
    for f in fichas
        .iter()
        .filter(|f| f.e.tirado == 0 && f.con_lo_demas(sale))
    {
        if let Some(n) = &f.l.numerada {
            let nueva = || (n.coleccion.clone(), Vec::new());
            let suya = hay
                .entry(formato::llano(&n.coleccion))
                .or_insert_with(nueva);
            suya.1.push((n.puesto, f.e.id));
        }
    }
    hay.retain(|_, (_, suyos)| suyos.len() >= POCAS);
    let mut hechas: Vec<(u32, Hecha)> = hay
        .into_values()
        .map(|(nombre, mut suyos)| {
            suyos.sort_unstable();
            let primera = suyos.first().map_or(0, |(puesto, _)| *puesto);
            let ids = suyos.into_iter().map(|(_, id)| id).collect();
            (primera, Hecha { nombre, ids })
        })
        .collect();
    hechas.sort_by(|a, b| (a.0, &a.1.nombre).cmp(&(b.0, &b.1.nombre)));
    hechas.into_iter().map(|(_, h)| h).collect()
}

/// Una numeración: hasta dónde llega, cuántas hay y qué números faltan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Numeracion {
    pub hasta: u32,
    pub hay: usize,
    pub faltan: Vec<u32>,
}

/// Las numeraciones de esos archivos, la más larga delante. Dos colecciones de la misma carpeta pueden compartir una, y
/// entonces los números de la otra no son huecos: «UCM» y «Fuera del UCM» van intercaladas del 1 al 76.
pub fn numeraciones(fichas: &[Arc<Ficha>]) -> Vec<Numeracion> {
    let mut por: BTreeMap<(Option<&Path>, String), BTreeSet<u32>> = BTreeMap::new();
    for f in fichas.iter().filter(|f| f.e.tirado == 0) {
        if let Some(n) = &f.l.numerada {
            let suya = (f.e.ruta.parent(), formato::llano(&n.coleccion));
            por.entry(suya).or_default().insert(n.puesto);
        }
    }
    let mut juntas: Vec<(Option<&Path>, BTreeSet<u32>)> = Vec::new();
    for ((carpeta, _), suyos) in por {
        let comparte = |(c, otros): &&mut (Option<&Path>, BTreeSet<u32>)| {
            *c == carpeta && otros.is_disjoint(&suyos)
        };
        match juntas.iter_mut().find(comparte) {
            Some((_, otros)) => otros.extend(suyos),
            None => juntas.push((carpeta, suyos)),
        }
    }
    let mut hay: Vec<Numeracion> = juntas
        .into_iter()
        .filter(|(_, suyos)| suyos.len() >= POCAS)
        .filter_map(|(_, suyos)| {
            let hasta = *suyos.last()?;
            Some(Numeracion {
                hasta,
                hay: suyos.len(),
                faltan: (1..hasta).filter(|n| !suyos.contains(n)).collect(),
            })
        })
        .collect();
    hay.sort_by_key(|n| std::cmp::Reverse(n.hay));
    hay
}

/// Pone en colecciones lo que viene numerado, por su número y aunque falte alguna. La que ya existía se ordena, y lo que
/// ella hubiera añadido a mano se queda detrás. Dice cuántas ha creado o cambiado, y nada si no hay ninguna numerada.
pub fn poner_en_orden(s: &mut State) -> Option<usize> {
    let hechas = s.biblioteca.numeradas.clone();
    if hechas.is_empty() {
        return None;
    }
    let mut cambian = 0;
    for h in hechas {
        let llano = formato::llano(&h.nombre);
        let ya = |c: &&Coleccion| c.regla.is_none() && formato::llano(&c.nombre) == llano;
        let Some(c) = s.biblioteca.colecciones.iter().find(ya).cloned() else {
            acciones::crear_coleccion(s, &h.nombre, h.ids);
            cambian += 1;
            continue;
        };
        let mano = c.elementos.iter().filter(|id| !h.ids.contains(id));
        let orden: Vec<i64> = h.ids.iter().chain(mano).copied().collect();
        if orden != c.elementos {
            acciones::reordenar_coleccion(s, c.id, orden);
            cambian += 1;
        }
    }
    contar(s);
    Some(cambian)
}

/// Las que no se han creado ni rechazado.
pub(crate) fn contar(s: &mut State) {
    let b = &s.biblioteca;
    let no = &s.preferencias.biblioteca.hechas_no;
    let sin_decidir = |h: &&Hecha| {
        let llano = formato::llano(&h.nombre);
        let creada = |c: &Coleccion| formato::llano(&c.nombre) == llano;
        !no.contains(&llano) && !b.colecciones.iter().any(creada)
    };
    s.biblioteca.hechas = b.numeradas.iter().filter(sin_decidir).cloned().collect();
}

/// Las que se ofrecen ahora: solo donde se verían.
pub fn se_ofrecen(s: &State) -> &[Hecha] {
    let b = &s.biblioteca;
    let aqui = b.dentro.is_none()
        && matches!(
            b.sitio,
            Sitio::Todo | Sitio::Clase(Clase::Peliculas | Clase::Series | Clase::Videos)
        );
    if aqui { &b.hechas } else { &[] }
}

/// «Tus archivos ya traen dos colecciones: «UCM», de 38, y «Fuera del UCM», de 37».
pub fn dicho(hechas: &[Hecha]) -> String {
    /// Las demás se cuentan.
    const NOMBRADAS: usize = 3;
    let una = |h: &Hecha| {
        let n = formato::cantidad(h.ids.len() as u64);
        tf!("«{}», de {n}", h.nombre)
    };
    let mut partes: Vec<String> = hechas.iter().take(NOMBRADAS).map(una).collect();
    if hechas.len() > NOMBRADAS {
        partes.push(tf!("{} más", hechas.len() - NOMBRADAS));
    }
    let lista = match partes.as_slice() {
        [demas @ .., ultima] if !demas.is_empty() => tf!("{}, y {ultima}", demas.join(", ")),
        otras => otras.concat(),
    };
    match hechas.len() {
        1 => tf!("Tus archivos ya traen una colección: {lista}"),
        n => tf!("Tus archivos ya traen {n} colecciones: {lista}"),
    }
}

/// La persona dice si las quiere.
pub fn contestar(s: &mut State, si: bool) {
    let hechas = std::mem::take(&mut s.biblioteca.hechas);
    if !si {
        let no = hechas.iter().map(|h| formato::llano(&h.nombre));
        let no: Vec<String> = no.collect();
        runtime::preferir(s, |p| p.biblioteca.hechas_no.extend(no));
        return;
    }
    let nombres: Vec<String> = hechas.iter().map(|h| tf!("«{}»", h.nombre)).collect();
    let antes = s.biblioteca.colecciones.len();
    for h in hechas {
        acciones::crear_coleccion(s, &h.nombre, h.ids);
    }
    // De la que no se haya podido ya se ha dicho por qué.
    if nombres.len() > 1 && s.biblioteca.colecciones.len() == antes + nombres.len() {
        let dicho = tf!("Colecciones creadas: {}", nombres.join(t!(" y ")));
        s.avisar(Tono::Bien, dicho);
    }
}

#[cfg(test)]
#[path = "tests_hechas.rs"]
mod tests;
