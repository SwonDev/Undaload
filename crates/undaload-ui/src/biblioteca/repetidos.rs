//! Lo que ocupa cada cosa y lo que está repetido: los mismos bytes en varios sitios, cuánto se recupera de
//! verdad y cuál se queda. Nada se tira solo.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use undaload_engines::EngineKind;
use undaload_engines::biblioteca::duplicados::Iguales;

use super::{Ficha, acciones};
use crate::runtime::Evento;
use crate::state::State;

/// En qué está la búsqueda.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Paso {
    /// No se ha pedido.
    #[default]
    Nada,
    /// Leyendo los que miden lo mismo: cuántos lleva y cuántos son.
    Buscando(usize, usize),
    /// Los que hay, de más a menos espacio.
    Listo(Vec<Iguales>),
}

#[derive(Debug, Default)]
pub struct Repetidos {
    pub paso: Paso,
    /// Cuál se queda de cada grupo, por el primero de los suyos.
    pub se_queda: HashMap<i64, i64>,
    parar: Arc<AtomicBool>,
    vez: u64,
}

pub enum Noticia {
    Avance(u64, usize, usize),
    Listo(u64, Vec<Iguales>),
}

/// Busca los repetidos.
pub fn buscar(s: &mut State) {
    parar(s);
    let r = &mut s.biblioteca.repetidos;
    r.vez += 1;
    r.parar = Arc::new(AtomicBool::new(false));
    r.paso = Paso::Buscando(0, 0);
    let (vez, parar) = (r.vez, Arc::clone(&r.parar));
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.runtime.spawn_blocking(move || {
        let avisa = buzon.clone();
        let hay = motores.duplicados(&parar, move |van, total| {
            avisa.enviar(Evento::Biblioteca(super::Noticia::Repetidos(
                Noticia::Avance(vez, van, total),
            )));
        });
        if !parar.load(Ordering::Relaxed) {
            buzon.enviar(Evento::Biblioteca(super::Noticia::Repetidos(
                Noticia::Listo(vez, hay.unwrap_or_default()),
            )));
        }
    });
}

/// Deja de buscar.
pub fn parar(s: &mut State) {
    let r = &mut s.biblioteca.repetidos;
    r.parar.store(true, Ordering::Relaxed);
    if matches!(r.paso, Paso::Buscando(..)) {
        r.paso = Paso::Nada;
    }
}

pub(super) fn recibir(s: &mut State, noticia: Noticia) {
    match noticia {
        Noticia::Avance(vez, van, total) if vez == s.biblioteca.repetidos.vez => {
            if let Paso::Buscando(..) = s.biblioteca.repetidos.paso {
                s.biblioteca.repetidos.paso = Paso::Buscando(van, total);
            }
        }
        Noticia::Listo(vez, hay) if vez == s.biblioteca.repetidos.vez => {
            s.biblioteca.repetidos.paso = Paso::Listo(hay);
            s.biblioteca.despejar.sucia = true;
        }
        Noticia::Avance(..) | Noticia::Listo(..) => {}
    }
}

/// Cuál se queda de un grupo: el que haya elegido la persona; si no, uno que se comparta, y si no, el más
/// antiguo.
pub fn queda(s: &State, grupo: &Iguales) -> i64 {
    let primero = grupo.elementos.first().map_or(0, |c| c.id);
    if let Some(elegido) = s.biblioteca.repetidos.se_queda.get(&primero) {
        return *elegido;
    }
    let se_comparte = |id: i64| {
        s.biblioteca
            .ficha(id)
            .and_then(|f| f.e.descarga.as_deref())
            .and_then(|d| s.fila_por_id(d))
            .is_some_and(|f| matches!(f.motor, EngineKind::Rqbit | EngineKind::Amule))
    };
    grupo
        .elementos
        .iter()
        .map(|c| c.id)
        .find(|id| se_comparte(*id))
        .unwrap_or(primero)
}

/// Elige cuál se queda.
pub fn elegir(s: &mut State, grupo: i64, queda: i64) {
    s.biblioteca.repetidos.se_queda.insert(grupo, queda);
    s.biblioteca.despejar.sucia = true;
}

/// Lleva a la Papelera los demás de un grupo.
pub fn tirar_los_demas(s: &mut State, grupo: i64) {
    let Paso::Listo(hay) = &s.biblioteca.repetidos.paso else {
        return;
    };
    let Some(suyo) = hay
        .iter()
        .find(|g| g.elementos.first().is_some_and(|c| c.id == grupo))
    else {
        return;
    };
    let queda = queda(s, suyo);
    let sobran: Vec<i64> = suyo
        .elementos
        .iter()
        .map(|c| c.id)
        .filter(|id| *id != queda)
        .collect();
    acciones::tirar(s, &sobran);
}

/// ¿Está de verdad? Uno que ya no está en su sitio no es otra copia.
fn sigue(f: &Ficha) -> bool {
    f.e.tirado == 0 && !f.e.falta
}

/// De qué no quedaría ninguna copia si se tiran esos: lo que se tiene repetido y se lleva entero. Nada si queda
/// alguna de cada.
pub fn se_van_todas(s: &State, ids: &BTreeSet<i64>) -> Option<String> {
    if ids.len() < 2 {
        return None;
    }
    // Lo leído otras veces vale aunque ahora no se hayan buscado.
    let mut por_huella: HashMap<&str, Vec<i64>> = HashMap::new();
    for f in s.biblioteca.fichas.iter().filter(|f| sigue(f)) {
        if let Some(huella) = f.e.huella.as_deref() {
            por_huella.entry(huella).or_default().push(f.e.id);
        }
    }
    let buscados = vigentes(s)
        .into_iter()
        .map(|g| g.elementos.iter().map(|c| c.id).collect());
    let titulos: BTreeSet<String> = buscados
        .chain(por_huella.into_values())
        .filter(|g: &Vec<i64>| g.len() > 1 && g.iter().all(|id| ids.contains(id)))
        .filter_map(|g| s.biblioteca.ficha(g[0]))
        .map(|f| {
            if !f.con_lo_demas(s.biblioteca.sale) {
                t!("algo de Adultos").to_owned()
            } else {
                tf!("«{}»", f.l.titulo)
            }
        })
        .collect();
    let mas = titulos.len().saturating_sub(1);
    let primero = titulos.into_iter().next()?;
    Some(match mas {
        0 => primero,
        1 => tf!("{primero} y otro más"),
        n => tf!("{primero} y otros {n}"),
    })
}

/// Lo mismo, para los archivos de esas descargas.
pub fn se_van_con(s: &State, descargas: &HashSet<&str>) -> Option<String> {
    let suyos = s.biblioteca.fichas.iter().filter(|f| {
        let de = f.e.descarga.as_deref();
        de.is_some_and(|d| descargas.contains(d))
    });
    se_van_todas(s, &suyos.map(|f| f.e.id).collect())
}

/// Los grupos que siguen teniendo más de uno: lo que se acaba de tirar ya no cuenta.
pub fn vigentes(s: &State) -> Vec<Iguales> {
    let Paso::Listo(hay) = &s.biblioteca.repetidos.paso else {
        return Vec::new();
    };
    hay.iter()
        .filter_map(|g| {
            let mut g = g.clone();
            g.elementos
                .retain(|c| s.biblioteca.ficha(c.id).is_some_and(sigue));
            (g.elementos.len() > 1).then_some(g)
        })
        .collect()
}
