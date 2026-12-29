//! Al acabar un disco, seguir con algo parecido de lo que ya se tiene. Se añade a la cola cuando empieza la última, para
//! que el paso de una a otra sea como entre dos cualesquiera.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use super::cola::{Repetir, Tema};
use super::indice::{Dicho, Indice};
use crate::formato;
use crate::state::State;

/// Las que se añaden de cada vez.
const CUANTAS: usize = 10;
/// Las de un mismo disco: seguir no es ponerlo entero.
const DE_UN_DISCO: usize = 2;
/// Años que se dan por la misma época.
const EPOCA: u16 = 6;

/// Alarga la cola si se le ha pedido y suena la última.
pub(crate) fn alargar(s: &mut State) {
    let m = &s.musica;
    if m.cola.repetir != Repetir::Parecido || m.cola.quedan() > 0 {
        return;
    }
    let Some(t) = m.cola.actual() else { return };
    let Some(ultima) = m.indice.en(&t.pieza.ruta) else {
        return;
    };
    let ya: HashSet<usize> = m
        .cola
        .temas()
        .iter()
        .filter_map(|t| m.indice.en(&t.pieza.ruta))
        .collect();
    let gusta = |i: usize| m.fichas.get(i).is_some_and(|c| c.oida.favorita);
    let suyas = elegir(&m.indice, ultima, &ya, gusta, t.n);
    let temas: Vec<Tema> = suyas
        .iter()
        .filter_map(|i| Some(Tema::de(m.fichas.get(*i)?)))
        .collect();
    if !temas.is_empty() {
        s.musica.cola.al_final(temas);
    }
}

/// Lo que se parecen dos canciones. Cero, si no tienen que ver.
fn parecido(a: &Dicho, b: &Dicho) -> u32 {
    let igual = |x: &str, y: &str| !x.is_empty() && formato::llano(x) == formato::llano(y);
    let artista = igual(&a.artista, &b.artista) || igual(&a.de_quien, &b.de_quien);
    let genero = igual(&a.genero, &b.genero);
    if !artista && !genero {
        return 0;
    }
    let epoca = a
        .ano
        .zip(b.ano)
        .is_some_and(|(x, y)| x.abs_diff(y) <= EPOCA);
    4 * u32::from(genero) + 3 * u32::from(artista) + 2 * u32::from(epoca)
}

/// Las más parecidas a `ultima` que no estén ya, mezcladas. `vez` cambia la mezcla de una a otra.
fn elegir(
    indice: &Indice,
    ultima: usize,
    ya: &HashSet<usize>,
    gusta: impl Fn(usize) -> bool,
    vez: u64,
) -> Vec<usize> {
    let Some(suya) = indice.dicho.get(ultima).filter(|d| !d.libro) else {
        return Vec::new();
    };
    let mut hay: Vec<(u32, u64, usize)> = indice
        .canciones
        .iter()
        .filter(|i| **i != ultima && !ya.contains(i))
        .filter_map(|i| {
            let otra = indice.dicho.get(*i)?;
            let nota = parecido(suya, otra);
            let mut azar = DefaultHasher::new();
            (vez, i).hash(&mut azar);
            (nota > 0).then(|| (nota + u32::from(gusta(*i)), azar.finish(), *i))
        })
        .collect();
    hay.sort_unstable_by_key(|(nota, azar, _)| (std::cmp::Reverse(*nota), *azar));
    let mut de_cada: HashMap<(&str, &str), usize> = HashMap::new();
    hay.into_iter()
        .map(|(.., i)| i)
        .filter(|i| {
            let d = &indice.dicho[*i];
            let van = de_cada.entry((&d.de_quien, &d.album)).or_default();
            *van += 1;
            *van <= DE_UN_DISCO
        })
        .take(CUANTAS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn una(artista: &str, album: &str, genero: &str, ano: u16) -> Dicho {
        Dicho {
            titulo: "x".into(),
            artista: artista.into(),
            de_quien: artista.into(),
            album: album.into(),
            genero: genero.into(),
            ano: Some(ano),
            ..Dicho::default()
        }
    }

    #[test]
    fn sigue_con_lo_parecido_sin_repetir_ni_poner_un_disco_entero() {
        let mut dicho = vec![una("Ana", "Mar", "Jazz", 1960)];
        dicho.extend((0..5).map(|_| una("Bea", "Sal", "jazz", 1962)));
        dicho.push(una("Ana", "Otro", "Pop", 1990));
        dicho.push(una("Eva", "Ruido", "Metal", 1961));
        dicho.push(una("Luz", "Voz", "Jazz", 2010));
        let indice = Indice {
            canciones: (0..dicho.len()).collect(),
            dicho,
            ..Indice::default()
        };
        let ya = HashSet::from([0]);
        let van = elegir(&indice, 0, &ya, |_| false, 1);
        assert_eq!(
            van.iter().filter(|i| (1..=5).contains(*i)).count(),
            DE_UN_DISCO
        );
        assert!(
            (1..=5).contains(&van[0]),
            "lo más parecido, delante: {van:?}"
        );
        assert!(
            van.contains(&6) && van.contains(&8),
            "la misma artista y el mismo género"
        );
        assert!(
            !van.contains(&0) && !van.contains(&7),
            "ni la que suena ni lo que no tiene que ver"
        );
        // Lo que gusta va antes que lo que se parece igual.
        let van = elegir(&indice, 0, &ya, |i| i == 4, 1);
        assert_eq!(van[0], 4);
        assert!(
            elegir(&indice, 7, &ya, |_| false, 1).is_empty(),
            "sin nada parecido, se acaba"
        );
    }
}
