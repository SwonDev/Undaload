//! «Quiero ver»: lo que apetece ver, se tenga o no. Lo que ya está en la Biblioteca va en una colección de las de
//! siempre, que se reconoce por su número y se puede renombrar. De lo que aún no se tiene se guarda el título, y pasa a
//! la colección en cuanto llega. Lo que se ve entero sale solo.

use std::path::Path;

use undaload_engines::store::Coleccion;

use crate::biblioteca::{Clase, Ficha, Sitio, acciones};
use crate::formato;
use crate::runtime::preferir;
use crate::state::{State, Tono};

/// Títulos que se guardan de lo que aún no se tiene.
pub(crate) const MAX: usize = 200;

/// La colección, si ya se ha hecho y sigue ahí.
pub fn suya(s: &State) -> Option<&Coleccion> {
    let id = s.preferencias.quiero_ver?;
    s.biblioteca.colecciones.iter().find(|c| c.id == id)
}

/// Se está mirando.
pub fn se_mira(s: &State) -> bool {
    suya(s).is_some_and(|c| s.biblioteca.sitio == Sitio::Coleccion(c.id))
}

/// La colección, haciéndola si no la hay.
fn hacerla(s: &mut State) -> Option<i64> {
    if let Some(c) = suya(s) {
        return Some(c.id);
    }
    let id = acciones::coleccion_callada(s, t!("Quiero ver"));
    preferir(s, |p| p.quiero_ver = Some(id));
    Some(id)
}

/// Mete unos cuantos de la Biblioteca.
pub fn meter(s: &mut State, ids: &[i64]) {
    if let Some(id) = hacerla(s) {
        acciones::a_la_coleccion(s, id, ids);
    }
}

/// Apunta algo que aún no se tiene, por su título.
pub fn apuntar(s: &mut State, titulo: &str) {
    let titulo = titulo.trim().to_owned();
    if titulo.is_empty() || hacerla(s).is_none() {
        return;
    }
    let llano = formato::llano(&titulo);
    if s.preferencias
        .por_ver
        .iter()
        .any(|t| formato::llano(t) == llano)
    {
        s.avisar(Tono::Bien, tf!("«{titulo}» ya estaba en «Quiero ver»"));
        return;
    }
    s.avisar(
        Tono::Bien,
        tf!("«{titulo}» se queda en «Quiero ver», en la Biblioteca"),
    );
    preferir(s, |p| {
        p.por_ver.insert(0, titulo);
        p.por_ver.truncate(MAX);
    });
}

pub fn olvidar(s: &mut State, titulo: &str) {
    preferir(s, |p| p.por_ver.retain(|t| t != titulo));
}

fn es_de_ver(f: &Ficha) -> bool {
    let se_ve = matches!(f.l.clase, Clase::Peliculas | Clase::Series | Clase::Videos);
    se_ve && f.e.tirado == 0 && !f.e.falta && !f.adulta
}

/// Lo que se quería ver y ya ha llegado pasa a la colección.
pub(crate) fn al_llegar(s: &mut State) {
    if s.preferencias.por_ver.is_empty() || suya(s).is_none() {
        return;
    }
    let han_llegado: Vec<(String, i64)> = s
        .preferencias
        .por_ver
        .iter()
        .filter_map(|t| {
            let quiere = formato::llano(t);
            let suya = |f: &&std::sync::Arc<Ficha>| {
                es_de_ver(f) && formato::llano(&crate::fuera::titulo_de(f)) == quiere
            };
            Some((t.clone(), s.biblioteca.fichas.iter().find(suya)?.e.id))
        })
        .collect();
    if han_llegado.is_empty() {
        return;
    }
    // Antes de tocar la colección, que vuelve a mirar la Biblioteca.
    preferir(s, |p| {
        p.por_ver
            .retain(|t| !han_llegado.iter().any(|(l, _)| l == t))
    });
    let ids: Vec<i64> = han_llegado.into_iter().map(|(_, id)| id).collect();
    cambiar(s, |c| {
        for id in ids {
            if !c.elementos.contains(&id) {
                c.elementos.push(id);
            }
        }
    });
}

/// Se ha visto entero: ya no hace falta que esté.
pub(crate) fn visto(s: &mut State, ruta: &Path) {
    let suyo = |id: &i64| {
        s.biblioteca
            .ficha(*id)
            .is_some_and(|f| f.e.ruta.ends_with(ruta))
    };
    let Some(id) = suya(s).and_then(|c| c.elementos.iter().copied().find(suyo)) else {
        return;
    };
    cambiar(s, |c| c.elementos.retain(|e| *e != id));
}

fn cambiar(s: &mut State, cambio: impl FnOnce(&mut Coleccion)) {
    if let Some(mut c) = suya(s).cloned() {
        cambio(&mut c);
        acciones::guardar_coleccion(s, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biblioteca::tests::{con, elemento};

    #[test]
    fn lo_que_llega_pasa_a_la_coleccion_y_lo_visto_sale() {
        let mut s = con(vec![
            elemento(1, "Metropolis (1927).mkv"),
            elemento(2, "Otra cosa.mkv"),
        ]);
        apuntar(&mut s, "Nosferatu");
        apuntar(&mut s, "nosferatu");
        assert_eq!(s.preferencias.por_ver, ["Nosferatu"], "una vez");
        let id = suya(&s).expect("hecha").id;
        let titulo = crate::fuera::titulo_de(&s.biblioteca.fichas[0]);
        apuntar(&mut s, &titulo);
        al_llegar(&mut s);
        assert_eq!(s.preferencias.por_ver, ["Nosferatu"]);
        let c = suya(&s).expect("sigue");
        assert_eq!((c.id, c.elementos.len()), (id, 1));
        visto(&mut s, Path::new("Otra cosa.mkv"));
        assert_eq!(suya(&s).expect("sigue").elementos.len(), 1, "no era esa");
        visto(&mut s, Path::new("Metropolis (1927).mkv"));
        assert!(suya(&s).expect("sigue").elementos.is_empty());
        olvidar(&mut s, "Nosferatu");
        assert!(s.preferencias.por_ver.is_empty());
    }
}
