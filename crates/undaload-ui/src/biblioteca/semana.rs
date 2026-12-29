//! La semana, si se activa: qué ha llegado, qué está sin ver y qué estrena quien se sigue. Sale de lo que ya
//! sabe la app en este Mac, no se guarda aparte ni sale de él, y no avisa de nada: está ahí para quien la mire.

use std::collections::{BTreeMap, HashSet};

use super::{Clase, avance, filas_por_id};
use crate::descarga::Acceso;
use crate::state::State;

const SIETE_DIAS: i64 = 7 * 86_400;
/// Las que se enseñan con su portada, y las que se ofrecen para ver.
const PORTADAS: usize = 5;
const POR_VER: usize = 3;

/// Lo de los últimos siete días.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Semana {
    /// Cuántas cosas han llegado: un capítulo es una, y un disco también.
    pub llegado: usize,
    pub bytes: u64,
    /// De qué clase, de más a menos.
    pub clases: Vec<(Clase, usize)>,
    /// Uno de cada una de las últimas, para su portada.
    pub ultimas: Vec<i64>,
    /// Lo que ha llegado y no se ha empezado, lo último primero.
    pub por_ver: Vec<i64>,
    pub sin_ver: usize,
    pub vistas: usize,
    /// Episodios y obras nuevas de lo que se sigue.
    pub estrenos: usize,
    /// Lo que se va a emitir de las series que se tienen: la serie, su clave, el episodio y el día.
    pub por_salir: Vec<PorSalir>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PorSalir {
    pub serie: String,
    pub clave: String,
    pub temporada: u32,
    pub episodio: u32,
    /// «2026-12-26».
    pub dia: String,
}

/// Los días que se miran hacia delante, y cuántos se enseñan.
const DIAS: i64 = 30;
const CABEN: usize = 12;

/// Lo que se emite en los próximos días de las series que se tienen, lo primero antes.
fn por_salir(s: &State, ahora: i64) -> Vec<PorSalir> {
    let b = &s.biblioteca;
    let hoy = crate::formato::dia_y_hora(ahora).0;
    let tope = crate::formato::dia_y_hora(ahora + DIAS * 86_400).0;
    let mut vistas = HashSet::new();
    let mut hay: Vec<PorSalir> = b
        .fichas
        .iter()
        .filter(|f| f.e.tirado == 0 && f.con_lo_demas(b.sale))
        .filter_map(|f| f.obra.as_ref())
        .filter(|o| o.serie && vistas.insert(o.clave.as_str()))
        .filter_map(|o| {
            let (temporada, episodio, dia) =
                super::obras::proximo(b.saber.detalle(&o.clave)?, &hoy)?;
            (dia <= tope).then(|| PorSalir {
                serie: o.titulo.clone(),
                clave: o.clave.clone(),
                temporada,
                episodio,
                dia,
            })
        })
        .collect();
    hay.sort_by(|a, b| (&a.dia, &a.serie).cmp(&(&b.dia, &b.serie)));
    hay.truncate(CABEN);
    hay
}

/// La semana hasta `ahora`. Nada si está apagada o no ha pasado nada: vacía no se enseña.
pub fn de(s: &State, ahora: i64) -> Option<Semana> {
    if !s.preferencias.semana {
        return None;
    }
    let filas = filas_por_id(s);
    let b = &s.biblioteca;
    let mut nuevas: Vec<_> = b
        .fichas
        .iter()
        .filter(|f| {
            let e = &f.e;
            let de_ahora = e.anadido > ahora - SIETE_DIAS && e.anadido <= ahora;
            de_ahora && e.bajado && e.tirado == 0 && !e.falta && f.con_lo_demas(b.sale)
        })
        // Solo cuenta lo que se ha comprobado y está bien.
        .filter(|f| super::acceso(s, super::fila_de(&filas, &f.e), &f.e) == Acceso::Libre)
        .collect();
    nuevas.sort_by_key(|f| (std::cmp::Reverse(f.e.anadido), f.e.id));
    let mut semana = Semana {
        estrenos: crate::novedades::episodios(s, ahora).count()
            + crate::novedades::obras(s, ahora).count(),
        por_salir: por_salir(s, ahora),
        ..Semana::default()
    };
    let mut juntas: HashSet<&str> = HashSet::new();
    let mut series: HashSet<&str> = HashSet::new();
    let mut clases: BTreeMap<Clase, usize> = BTreeMap::new();
    for f in nuevas {
        semana.bytes += f.e.tamano;
        let grupo = f.l.grupo.as_ref().map(|g| g.clave.as_str());
        // Las canciones de un disco o las fotos de un álbum llegan juntas y son una cosa.
        let de_un_disco = grupo.filter(|_| matches!(f.l.clase, Clase::Musica | Clase::Imagenes));
        if de_un_disco.is_some_and(|g| !juntas.insert(g)) {
            continue;
        }
        semana.llegado += 1;
        *clases.entry(f.l.clase).or_default() += 1;
        // De una temporada, una portada.
        if semana.ultimas.len() < PORTADAS && grupo.is_none_or(|g| series.insert(g)) {
            semana.ultimas.push(f.e.id);
        }
        let se_mira = matches!(
            f.l.clase,
            Clase::Peliculas | Clase::Series | Clase::Videos | Clase::Comics | Clase::Libros
        );
        match avance(s, f) {
            Some(_) => semana.vistas += 1,
            None if se_mira => {
                semana.sin_ver += 1;
                if semana.por_ver.len() < POR_VER {
                    semana.por_ver.push(f.e.id);
                }
            }
            None => {}
        }
    }
    semana.clases = clases.into_iter().collect();
    semana.clases.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    (semana.llegado > 0 || semana.estrenos > 0 || !semana.por_salir.is_empty()).then_some(semana)
}

/// La enciende o la apaga. Al apagarla no queda nada: no se había guardado nada.
pub fn alternar(s: &mut State) {
    crate::runtime::preferir(s, |p| p.semana = !p.semana);
    if !s.preferencias.semana && s.biblioteca.sitio == super::Sitio::Semana {
        super::ir(s, super::Sitio::Todo);
    }
}

/// La calcula cuando se está mirando y algo ha cambiado: con miles de archivos no se puede en cada vista.
pub(crate) fn latir(s: &mut State) -> bool {
    let se_mira = s.pantalla == crate::state::Pantalla::Biblioteca
        && s.biblioteca.sitio == super::Sitio::Semana;
    if !se_mira || std::mem::replace(&mut s.biblioteca.semana_al_dia, true) {
        return false;
    }
    s.biblioteca.semana = de(s, crate::consultor::ahora());
    true
}
