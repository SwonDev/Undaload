//! Lo que se tiene más de una vez, sea el mismo archivo o la misma obra peor vista, y cuál sobra. Lo calcula la app con
//! lo que sabe de cada uno: quien proponga tirar algo por repetido solo puede elegir entre lo que sale de aquí.
//!
//! Ante la duda no sobra: otro idioma, otro montaje, la segunda parte o una calidad que no se sabe van aparte, para que
//! lo mire la persona.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use undaload_brain::lista::Obra;

use super::{Clase, Ficha, despejar, filas_por_id, repetidos};
use crate::descarga::Acceso;
use crate::state::State;

/// Una cosa y sus copias.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copias {
    pub se_queda: i64,
    /// Se pueden quitar: son lo mismo o se ven peor.
    pub sobran: Vec<i64>,
    /// Son de la misma obra, y no se sabe si sobran.
    pub dudosas: Vec<i64>,
    /// Llevan dentro los mismos bytes.
    pub iguales: bool,
}

/// Dicen que no es la misma película aunque se llame igual, o que solo es un trozo.
const DISTINGUEN: [&str; 24] = [
    "cd1",
    "cd2",
    "cd3",
    "disc1",
    "disc2",
    "disk1",
    "disk2",
    "part1",
    "part2",
    "parte1",
    "parte2",
    "pt1",
    "pt2",
    "extended",
    "extendida",
    "director",
    "directors",
    "unrated",
    "imax",
    "3d",
    "sample",
    "trailer",
    "extras",
    "comentada",
];

fn señas(f: &Ficha) -> BTreeSet<String> {
    let nombre = f.e.ruta.file_stem().unwrap_or_default().to_string_lossy();
    let llano = crate::formato::llano(&nombre);
    let sueltas: Vec<&str> = llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    // «CD 1» y «parte 2» también van separados.
    let juntas = sueltas.windows(2).map(|p| p.concat());
    let todas = sueltas.iter().map(|p| (*p).to_owned()).chain(juntas);
    todas.filter(|p| DISTINGUEN.contains(&p.as_str())).collect()
}

/// Lo que dice su nombre: calidad e idioma.
pub fn leida(f: &Ficha) -> Obra {
    let nombre = f.e.ruta.file_name().unwrap_or_default().to_string_lossy();
    crate::obra::para_comparar(&nombre, None, "vídeo").unwrap_or_default()
}

/// Todo lo que se tiene más de una vez. Lo de los mismos bytes, si se ha buscado.
pub fn todas(s: &State) -> Vec<Copias> {
    let filas = filas_por_id(s);
    let se_puede = |id: i64| {
        let f = s.biblioteca.ficha(id);
        f.is_some_and(|f| despejar::se_puede_quitar(s, &filas, f))
    };
    let mut hay = Vec::new();
    let mut ya: HashSet<i64> = HashSet::new();
    for g in repetidos::vigentes(s) {
        let se_queda = repetidos::queda(s, &g);
        let otras = g
            .elementos
            .iter()
            .map(|c| c.id)
            .filter(|id| *id != se_queda);
        let sobran: Vec<i64> = otras.collect();
        // Lo que es igual a otro ya no se compara: por él habla el que se queda.
        ya.extend(&sobran);
        hay.push(Copias {
            se_queda,
            sobran: sobran.into_iter().filter(|id| se_puede(*id)).collect(),
            dudosas: Vec::new(),
            iguales: true,
        });
    }
    let mut por_obra: BTreeMap<_, Vec<&Ficha>> = BTreeMap::new();
    for f in s.biblioteca.fichas.iter() {
        let esta = f.e.tirado == 0 && !f.e.falta && !f.de_servidor() && !ya.contains(&f.e.id);
        if let (true, Clase::Peliculas | Clase::Series, Some(o)) = (esta, f.l.clase, &f.obra) {
            por_obra
                .entry((o.clave.as_str(), f.parte))
                .or_default()
                .push(f);
        }
    }
    let limpia = |f: &Ficha| super::acceso(s, super::fila_de(&filas, &f.e), &f.e) == Acceso::Libre;
    for suyas in por_obra.into_values().filter(|c| c.len() > 1) {
        hay.extend(de_una_obra(&suyas, &se_puede, &limpia));
    }
    hay.retain(|c| {
        let se_ve = |id: &i64| {
            let f = s.biblioteca.ficha(*id);
            f.is_some_and(|f| crate::candado::deja_ver_la_ficha(s, f))
        };
        !(c.sobran.is_empty() && c.dudosas.is_empty())
            && std::iter::once(&c.se_queda)
                .chain(&c.sobran)
                .chain(&c.dudosas)
                .all(se_ve)
    });
    hay
}

fn de_una_obra(
    suyas: &[&Ficha],
    se_puede: &impl Fn(i64) -> bool,
    limpia: &impl Fn(&Ficha) -> bool,
) -> Option<Copias> {
    let mut leidas: Vec<(&Ficha, Obra, BTreeSet<String>)> =
        suyas.iter().map(|f| (*f, leida(f), señas(f))).collect();
    // La mejor delante; a igual calidad, la que más ocupa.
    leidas.sort_by_key(|(f, o, _)| std::cmp::Reverse((o.lineas, f.e.tamano, -f.e.id)));
    let ((mejor, suya, marcas), otras) = leidas.split_first()?;
    // La calidad la dice el nombre, y lo pone cualquiera: la que se queda tiene que estar limpia, o ser de la persona, y
    // no ocupar menos que la que se va.
    let de_fiar = limpia(mejor);
    let peor = |f: &Ficha, o: &Obra, m: &BTreeSet<String>| {
        de_fiar
            && mejor.e.tamano >= f.e.tamano
            && o.lineas.is_some() == suya.lineas.is_some()
            && o.idioma == suya.idioma
            && m == marcas
    };
    let (sobran, dudosas): (Vec<_>, Vec<_>) = otras.iter().partition(|(f, o, m)| peor(f, o, m));
    let ids = |v: Vec<&(&Ficha, Obra, BTreeSet<String>)>| {
        v.iter().map(|(f, ..)| f.e.id).collect::<Vec<_>>()
    };
    Some(Copias {
        se_queda: mejor.e.id,
        sobran: ids(sobran).into_iter().filter(|id| se_puede(*id)).collect(),
        dudosas: ids(dudosas),
        iguales: false,
    })
}

impl Copias {
    /// Todas las de ese grupo.
    pub fn todas(&self) -> Vec<i64> {
        let suyas = std::iter::once(self.se_queda).chain(self.sobran.iter().copied());
        suyas.chain(self.dudosas.iter().copied()).collect()
    }
}

/// Cómo se llama su archivo, y en qué carpeta está.
pub fn donde_esta(f: &Ficha) -> (String, String) {
    let nombre = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
    let carpeta = f.e.ruta.parent().and_then(std::path::Path::file_name);
    (nombre(f.e.ruta.file_name()), nombre(carpeta))
}

/// Ella quiere conservar `queda`: ¿se puede quitar esta en su lugar? Han de ser copias de lo mismo.
pub fn en_lugar_de(s: &State, hay: &[Copias], id: i64, queda: i64) -> Option<i64> {
    let juntas = hay
        .iter()
        .map(Copias::todas)
        .any(|t| t.contains(&id) && t.contains(&queda));
    let filas = filas_por_id(s);
    let se_puede = s
        .biblioteca
        .ficha(id)
        .is_some_and(|f| despejar::se_puede_quitar(s, &filas, f));
    (id != queda && juntas && se_puede).then_some(queda)
}

/// La que se queda si se quita esta por repetida. Nada si no sobra.
pub fn por_cual(hay: &[Copias], id: i64) -> Option<i64> {
    hay.iter()
        .find(|c| c.sobran.contains(&id))
        .map(|c| c.se_queda)
}
