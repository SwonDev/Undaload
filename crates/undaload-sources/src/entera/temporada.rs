//! Una temporada: qué copias la traen, en qué idioma y cuáles hay que bajar para tenerla entera.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::idioma::Lengua;

/// Qué parte de una temporada trae una copia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alcance {
    /// Entera, según su título.
    Entera,
    /// Unos episodios seguidos.
    Tramo(u32, u32),
    /// Un trozo que no se sabe dónde acaba: «Parte 1».
    Trozo(u32),
}

impl Alcance {
    /// Qué parte trae de esos episodios, que van en orden y sin repetir.
    fn entre(self, emitidos: &[u32]) -> Range<usize> {
        match self {
            Self::Entera => 0..emitidos.len(),
            Self::Tramo(desde, hasta) => {
                let empieza = emitidos.partition_point(|n| *n < desde);
                empieza..emitidos.partition_point(|n| *n <= hasta).max(empieza)
            }
            Self::Trozo(_) => 0..0,
        }
    }
}

/// Cuántos episodios de los que quedan hay antes de cada uno.
struct Quedan(Vec<usize>);

impl Quedan {
    fn de(quedan: &[bool]) -> Self {
        let mut van = 0;
        let antes = quedan.iter().map(|q| {
            van += usize::from(*q);
            van
        });
        Self(std::iter::once(0).chain(antes).collect())
    }

    fn todos(&self) -> usize {
        self.0.last().copied().unwrap_or(0)
    }

    fn en(&self, trae: &Range<usize>) -> usize {
        self.0[trae.end] - self.0[trae.start]
    }
}

/// Una copia que trae algo de la temporada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pieza {
    /// Su puesto en la lista de copias.
    pub copia: usize,
    /// Qué trae.
    pub alcance: Alcance,
    /// En qué idioma.
    pub lengua: Lengua,
    /// Cuántas temporadas trae en total.
    pub temporadas: u32,
    /// Bytes.
    pub bytes: Option<u64>,
    /// Quienes la comparten.
    pub quienes: Option<u64>,
    /// Cuánto conviene frente a las demás: más es mejor.
    pub nota: u32,
    /// Se puede bajar.
    pub se_puede: bool,
    /// Día en que se publicó, «2026-03-14», si se sabe.
    pub publicada: Option<String>,
}

/// Un episodio según los datos públicos.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Episodio {
    /// Su número en la temporada.
    pub numero: u32,
    /// Día de emisión, «2026-03-14»; vacío si no se sabe.
    pub fecha: String,
    /// Cómo se titula; vacío si no se sabe.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub titulo: String,
}

/// Una temporada y todo lo que hay de ella.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Temporada {
    /// Qué número hace.
    pub numero: u32,
    /// Los episodios que ya se han emitido, si consta en datos públicos.
    pub emitidos: Option<Vec<u32>>,
    /// Cómo se titulan, de los emitidos que lo dicen.
    pub titulos: BTreeMap<u32, String>,
    /// Qué día se emitieron, de los que lo dicen: «2026-03-14».
    pub fechas: BTreeMap<u32, String>,
    /// El siguiente que falta por emitirse.
    pub por_salir: Option<Episodio>,
    /// Día del último emitido.
    pub ultimo: Option<String>,
    /// Lo que la trae.
    pub piezas: Vec<Pieza>,
}

/// Cuánto hay de una temporada en un idioma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hay {
    /// Todo lo emitido.
    Completa,
    /// Estos de tantos emitidos.
    Parte(usize, usize),
    /// Un paquete que dice traerla entera, sin nada con qué comprobarlo.
    Paquete,
    /// Tantos episodios, sin saber cuántos son.
    Sueltos(usize),
}

/// Qué hay que bajar para tener lo que falta de una temporada.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Las copias, por su puesto en la lista.
    pub copias: Vec<usize>,
    /// En qué idioma.
    pub lengua: Option<Lengua>,
    /// Los episodios que se consiguen con ellas.
    pub consigue: BTreeSet<u32>,
    /// Los que seguirían faltando, si se sabe cuántos son.
    pub faltan: Vec<u32>,
    /// Lo que ocupan; nada si alguna no lo dice.
    pub bytes: Option<u64>,
    /// Quienes comparten la que menos.
    pub quienes: Option<u64>,
    /// Trae también otras temporadas.
    pub de_mas: bool,
    /// Repite algo que ya se tiene.
    pub repite: bool,
}

/// Qué idiomas valen como uno solo: lo que está en castellano y en latino sirve para los dos.
#[must_use]
pub fn sirve_en(tiene: Lengua, pedida: Lengua) -> bool {
    tiene == pedida
        || tiene == Lengua::CastellanoYLatino
            && matches!(pedida, Lengua::Castellano | Lengua::Latino)
}

impl Temporada {
    /// Hasta qué episodio se había emitido cuando se publicó una copia. Un paquete que dice «Temporada 3» y
    /// es de antes del final no puede traer el final.
    fn emitidos_al_publicarse(&self, pieza: &Pieza, episodios: &[Episodio]) -> Option<u32> {
        let dia = pieza.publicada.as_deref()?;
        episodios
            .iter()
            .filter(|e| !e.fecha.is_empty() && e.fecha.as_str() <= dia)
            .map(|e| e.numero)
            .max()
    }

    /// Recorta los paquetes que se publicaron con la temporada a medias.
    pub(super) fn ajustar(&mut self, episodios: &[Episodio]) {
        let Some(todos) = &self.emitidos else { return };
        let ultimo = todos.iter().copied().max().unwrap_or(0);
        let recortes: Vec<Option<u32>> = self
            .piezas
            .iter()
            .map(|p| {
                (p.alcance == Alcance::Entera)
                    .then(|| self.emitidos_al_publicarse(p, episodios))
                    .flatten()
                    .filter(|n| *n < ultimo)
            })
            .collect();
        for (pieza, recorte) in self.piezas.iter_mut().zip(recortes) {
            if let Some(hasta) = recorte {
                pieza.alcance = Alcance::Tramo(1, hasta);
            }
        }
    }

    /// Los episodios que trae una pieza. De un paquete sin datos con qué contarlos no se sabe ninguno.
    #[must_use]
    pub fn trae(&self, pieza: &Pieza) -> BTreeSet<u32> {
        match (pieza.alcance, &self.emitidos) {
            (Alcance::Entera, Some(todos)) => todos.iter().copied().collect(),
            (Alcance::Tramo(desde, hasta), Some(todos)) => todos
                .iter()
                .copied()
                .filter(|n| (desde..=hasta).contains(n))
                .collect(),
            (Alcance::Tramo(desde, hasta), None) => (desde..=hasta).collect(),
            (Alcance::Entera, None) | (Alcance::Trozo(_), _) => BTreeSet::new(),
        }
    }

    /// La mejor copia de cada episodio en ese idioma y si lo trae suelto. Un paquete solo cuenta cuando no hay
    /// otra: quien pide un episodio no pide doce.
    #[must_use]
    pub fn por_episodio(&self, lengua: Lengua) -> BTreeMap<u32, (usize, bool)> {
        let mut mejores: BTreeMap<u32, (bool, u32, usize)> = BTreeMap::new();
        // Sin constar cuántos son, los que se sabe que hay, los traiga quien los traiga: un paquete entero los trae todos.
        let conocidos = match &self.emitidos {
            Some(_) => 0,
            None => self
                .piezas
                .iter()
                .filter_map(|p| self.trae(p).last().copied())
                .max()
                .unwrap_or(0),
        };
        for p in self.vivas(lengua) {
            let mut trae = self.trae(p);
            if trae.is_empty() && p.alcance == Alcance::Entera {
                trae = (1..=conocidos).collect();
            }
            let suelto = trae.len() == 1 && p.alcance != Alcance::Entera;
            let esta = (suelto, p.nota, p.copia);
            for n in trae {
                let ya = mejores.entry(n).or_insert(esta);
                if (esta.0, esta.1) > (ya.0, ya.1) {
                    *ya = esta;
                }
            }
        }
        mejores
            .into_iter()
            .map(|(n, (suelto, _, copia))| (n, (copia, suelto)))
            .collect()
    }

    fn vivas(&self, lengua: Lengua) -> impl Iterator<Item = &Pieza> {
        self.piezas
            .iter()
            .filter(move |p| p.se_puede && p.quienes != Some(0) && sirve_en(p.lengua, lengua))
    }

    /// Los idiomas en los que hay algo que se pueda bajar, en su orden.
    #[must_use]
    pub fn lenguas(&self) -> Vec<Lengua> {
        Lengua::TODAS
            .into_iter()
            .filter(|l| {
                let suya = |p: &Pieza| p.lengua == *l && p.se_puede && p.quienes != Some(0);
                self.piezas.iter().any(suya) && self.hay(*l).is_some()
            })
            .collect()
    }

    /// Cuánto hay en un idioma.
    #[must_use]
    pub fn hay(&self, lengua: Lengua) -> Option<Hay> {
        let mut juntos = BTreeSet::new();
        let (mut alguna, mut entera) = (false, false);
        for p in self.vivas(lengua) {
            alguna = true;
            entera |= p.alcance == Alcance::Entera;
            juntos.append(&mut self.trae(p));
        }
        if !alguna {
            return None;
        }
        Some(match &self.emitidos {
            Some(todos) if !todos.is_empty() && juntos.len() == todos.len() => Hay::Completa,
            // Solo hay un trozo que no se sabe de dónde a dónde va: no se cuenta con él.
            Some(_) if juntos.is_empty() => return None,
            Some(todos) => Hay::Parte(juntos.len(), todos.len()),
            None if entera => Hay::Paquete,
            None => Hay::Sueltos(juntos.len()),
        })
    }

    /// El idioma con el que conviene quedarse. Con uno pedido, ese aunque esté a medias; si no hay nada en él,
    /// y si no se pide ninguno, el que la da entera y mejor se entiende.
    #[must_use]
    pub fn mejor_lengua(&self, pedidas: &[Lengua]) -> Option<Lengua> {
        let hay = |l: Lengua| match self.hay(l)? {
            Hay::Completa | Hay::Paquete => Some(1_000),
            Hay::Parte(n, _) | Hay::Sueltos(n) => Some(n),
        };
        let pedida = pedidas
            .iter()
            .copied()
            .filter_map(|l| hay(l).filter(|n| *n > 0).map(|n| (n, l)))
            // A igualdad, la que se pidió antes.
            .reduce(|a, b| if b.0 > a.0 { b } else { a });
        if let Some((_, l)) = pedida {
            return Some(l);
        }
        self.lenguas()
            .into_iter()
            .filter(|l| *l != Lengua::CastellanoYLatino || self.hay(*l).is_some())
            .map(|l| (hay(l).unwrap_or(0), l))
            .reduce(|a, b| if b.0 > a.0 { b } else { a })
            .map(|(_, l)| l)
    }

    /// La mejor combinación para tener la temporada en ese idioma, sin contar lo que ya se tiene: un paquete,
    /// o los sueltos que la completen sin repetir.
    #[must_use]
    pub fn plan(&self, lengua: Lengua, tengo: &BTreeSet<u32>) -> Option<Plan> {
        let mut vivas: Vec<&Pieza> = self.vivas(lengua).collect();
        vivas.sort_by_key(|p| Reverse(p.nota));
        let Some(todos) = &self.emitidos else {
            return self.plan_a_ciegas(lengua, &vivas, tengo);
        };
        // Los emitidos, en orden: lo que trae una copia son siempre unos seguidos, y se cuenta restando. Con un conjunto
        // por copia y por vuelta, trescientos episodios sueltos eran noventa mil conjuntos.
        let emitidos: Vec<u32> = todos
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let vivas: Vec<(&Pieza, Range<usize>)> = vivas
            .into_iter()
            .map(|p| (p, p.alcance.entre(&emitidos)))
            .collect();
        let mut quedan: Vec<bool> = emitidos.iter().map(|n| !tengo.contains(n)).collect();
        let al_empezar = Quedan::de(&quedan);
        if al_empezar.todos() == 0 {
            return None;
        }
        let mut elegidas: Vec<&Pieza> = Vec::new();
        let mut cogidas: HashSet<usize> = HashSet::new();
        loop {
            let faltan = Quedan::de(&quedan);
            if faltan.todos() == 0 {
                break;
            }
            let mejor = vivas
                .iter()
                .map(|(p, trae)| {
                    let nuevos = faltan.en(trae);
                    (*p, trae, nuevos, trae.len() - nuevos)
                })
                .filter(|(p, _, nuevos, _)| *nuevos > 0 && !cogidas.contains(&p.copia))
                .max_by_key(|&(p, _, nuevos, repite)| {
                    // Lo que llega para todo lo que queda, primero; después, no traer temporadas de más ni
                    // repetir, y al final cuánto aporta y lo buena que es.
                    let acaba = nuevos == faltan.todos();
                    let limpia = p.temporadas == 1;
                    (
                        acaba && limpia && repite == 0,
                        limpia,
                        repite == 0 || nuevos > repite,
                        nuevos,
                        p.nota,
                    )
                });
            let Some((pieza, trae, ..)) = mejor else {
                break;
            };
            quedan[trae.clone()].fill(false);
            cogidas.insert(pieza.copia);
            elegidas.push(pieza);
        }
        // Un paquete que las trae todas vale más que diez sueltos si solo repite un poco.
        let faltaban = al_empezar.todos();
        let entero = vivas.iter().find(|(p, trae)| {
            p.temporadas == 1
                && al_empezar.en(trae) == faltaban
                && trae.len() - faltaban <= faltaban
        });
        if let Some((entero, _)) = entero
            && elegidas.len() > 1
        {
            elegidas = vec![entero];
            quedan.fill(false);
        }
        let sigue_faltando: Vec<u32> = emitidos
            .iter()
            .zip(&quedan)
            .filter_map(|(n, falta)| falta.then_some(*n))
            .collect();
        self.cerrar(lengua, &elegidas, sigue_faltando, tengo)
    }

    /// Sin saber cuántos episodios son: el mejor paquete o, si no lo hay, los sueltos que hay.
    fn plan_a_ciegas(
        &self,
        lengua: Lengua,
        vivas: &[&Pieza],
        tengo: &BTreeSet<u32>,
    ) -> Option<Plan> {
        let paquete = vivas
            .iter()
            .copied()
            .filter(|p| p.alcance == Alcance::Entera)
            .max_by_key(|p| (Reverse(p.temporadas), p.nota));
        if tengo.is_empty()
            && let Some(paquete) = paquete
        {
            return self.cerrar(lengua, &[paquete], Vec::new(), tengo);
        }
        let mut cubiertos = tengo.clone();
        let mut elegidas: Vec<&Pieza> = Vec::new();
        let mut tramos: Vec<&Pieza> = vivas
            .iter()
            .copied()
            .filter(|p| matches!(p.alcance, Alcance::Tramo(..)))
            .collect();
        tramos.sort_by_key(|p| (Reverse(self.trae(p).len()), Reverse(p.nota)));
        for p in tramos {
            let trae = self.trae(p);
            if trae.is_disjoint(&cubiertos) {
                cubiertos.extend(trae);
                elegidas.push(p);
            }
        }
        self.cerrar(lengua, &elegidas, Vec::new(), tengo)
    }

    fn cerrar(
        &self,
        lengua: Lengua,
        elegidas: &[&Pieza],
        faltan: Vec<u32>,
        tengo: &BTreeSet<u32>,
    ) -> Option<Plan> {
        if elegidas.is_empty() {
            return None;
        }
        let consigue: BTreeSet<u32> = elegidas.iter().flat_map(|p| self.trae(p)).collect();
        Some(Plan {
            copias: elegidas.iter().map(|p| p.copia).collect(),
            lengua: Some(lengua),
            repite: !consigue.is_disjoint(tengo),
            consigue,
            faltan,
            bytes: elegidas.iter().map(|p| p.bytes).sum(),
            quienes: elegidas.iter().filter_map(|p| p.quienes).min(),
            de_mas: elegidas.iter().any(|p| p.temporadas > 1),
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn pieza(copia: usize, alcance: Alcance, lengua: Lengua, nota: u32) -> Pieza {
        Pieza {
            copia,
            alcance,
            lengua,
            temporadas: 1,
            bytes: Some(1_000),
            quienes: Some(10),
            nota,
            se_puede: true,
            publicada: None,
        }
    }

    fn de_doce(piezas: Vec<Pieza>) -> Temporada {
        Temporada {
            numero: 1,
            emitidos: Some((1..=12).collect()),
            piezas,
            ..Temporada::default()
        }
    }

    const NADA: BTreeSet<u32> = BTreeSet::new();

    /// Como se calculaba hasta la 66, con un conjunto por copia y por vuelta.
    fn plan_de_antes(t: &Temporada, lengua: Lengua, tengo: &BTreeSet<u32>) -> Option<Plan> {
        let mut vivas: Vec<&Pieza> = t.vivas(lengua).collect();
        vivas.sort_by_key(|p| Reverse(p.nota));
        let todos = t.emitidos.as_ref()?;
        let faltan: BTreeSet<u32> = todos
            .iter()
            .copied()
            .filter(|n| !tengo.contains(n))
            .collect();
        if faltan.is_empty() {
            return None;
        }
        let mut elegidas: Vec<&Pieza> = Vec::new();
        let mut quedan = faltan.clone();
        while !quedan.is_empty() {
            let mejor = vivas
                .iter()
                .copied()
                .filter(|p| !elegidas.iter().any(|e| e.copia == p.copia))
                .map(|p| {
                    let trae = t.trae(p);
                    let nuevos = trae.intersection(&quedan).count();
                    (p, nuevos, trae.len() - nuevos)
                })
                .filter(|(_, nuevos, _)| *nuevos > 0)
                .max_by_key(|&(p, nuevos, repite)| {
                    // Lo que llega para todo lo que queda, primero; después, no traer temporadas de más ni
                    // repetir, y al final cuánto aporta y lo buena que es.
                    let acaba = nuevos == quedan.len();
                    let limpia = p.temporadas == 1;
                    (
                        acaba && limpia && repite == 0,
                        limpia,
                        repite == 0 || nuevos > repite,
                        nuevos,
                        p.nota,
                    )
                });
            let Some((pieza, ..)) = mejor else { break };
            for n in t.trae(pieza) {
                quedan.remove(&n);
            }
            elegidas.push(pieza);
        }
        // Un paquete que las trae todas vale más que diez sueltos si solo repite un poco.
        let entero = vivas.iter().copied().find(|p| {
            let trae = t.trae(p);
            p.temporadas == 1
                && faltan.is_subset(&trae)
                && trae.len() - faltan.len() <= faltan.len()
        });
        if let Some(entero) = entero
            && elegidas.len() > 1
        {
            elegidas = vec![entero];
        }
        let sigue_faltando: Vec<u32> = {
            let traen: BTreeSet<u32> = elegidas.iter().flat_map(|p| t.trae(p)).collect();
            faltan.difference(&traen).copied().collect()
        };
        t.cerrar(lengua, &elegidas, sigue_faltando, tengo)
    }

    /// Copias al azar, siempre las mismas: paquetes, tramos y sueltos, con lo que ya se tiene.
    #[test]
    fn el_plan_es_el_mismo_que_con_conjuntos() {
        let mut semilla = 7_u64;
        let mut azar = |hasta: u32| {
            semilla = semilla
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            u32::try_from(semilla >> 33).unwrap_or(0) % hasta
        };
        let mut con_plan = 0;
        for vez in 0..3_000 {
            let cuantos = 1 + azar(24);
            let piezas = (0..azar(20)).map(|i| {
                let desde = azar(cuantos + 3);
                let alcance = match azar(8) {
                    0 => Alcance::Entera,
                    1 => Alcance::Trozo(1),
                    2..=4 => Alcance::Tramo(desde, desde + azar(8)),
                    5 => Alcance::Tramo(desde + 2, desde),
                    _ => Alcance::Tramo(desde, desde),
                };
                let mut p = pieza(
                    (i / (1 + azar(2))) as usize,
                    alcance,
                    Lengua::Castellano,
                    azar(5),
                );
                p.temporadas = 1 + azar(3) / 2;
                p.quienes = Some(u64::from(azar(4)));
                p
            });
            let mut t = de_doce(piezas.collect());
            // Desordenados, con huecos y alguno repetido.
            t.emitidos = Some((0..=cuantos).map(|_| 1 + azar(cuantos)).collect());
            let tengo = (0..azar(6)).map(|_| 1 + azar(cuantos)).collect();
            let plan = t.plan(Lengua::Castellano, &tengo);
            con_plan += usize::from(plan.is_some());
            assert_eq!(
                plan,
                plan_de_antes(&t, Lengua::Castellano, &tengo),
                "{vez}: {t:?}"
            );
        }
        assert!(con_plan > 1_500, "{con_plan}");
    }

    #[test]
    fn un_paquete_antes_que_doce_sueltos() {
        let mut piezas: Vec<Pieza> = (1..=12)
            .map(|n| pieza(n as usize, Alcance::Tramo(n, n), Lengua::Castellano, 90))
            .collect();
        piezas.push(pieza(50, Alcance::Entera, Lengua::Castellano, 10));
        let t = de_doce(piezas);
        let plan = t.plan(Lengua::Castellano, &NADA).expect("hay con qué");
        assert_eq!(plan.copias, [50]);
        assert!(plan.faltan.is_empty());
        assert_eq!(t.hay(Lengua::Castellano), Some(Hay::Completa));
    }

    #[test]
    fn se_completa_con_tramos_sin_repetir_ninguno() {
        let t = de_doce(vec![
            pieza(1, Alcance::Tramo(1, 6), Lengua::Castellano, 10),
            pieza(2, Alcance::Tramo(5, 8), Lengua::Castellano, 99),
            pieza(3, Alcance::Tramo(7, 10), Lengua::Castellano, 10),
            pieza(4, Alcance::Tramo(11, 11), Lengua::Castellano, 10),
            pieza(5, Alcance::Tramo(12, 12), Lengua::Latino, 10),
        ]);
        let plan = t.plan(Lengua::Castellano, &NADA).expect("hay con qué");
        assert_eq!(plan.copias, [1, 3, 4]);
        assert_eq!(plan.faltan, [12], "el latino no rellena el castellano");
        assert_eq!(plan.bytes, Some(3_000));
        assert_eq!(t.hay(Lengua::Castellano), Some(Hay::Parte(11, 12)));
    }

    #[test]
    fn solo_se_pide_lo_que_falta() {
        let mut piezas = vec![pieza(50, Alcance::Entera, Lengua::Castellano, 90)];
        piezas.extend(
            (1..=12).map(|n| pieza(n as usize, Alcance::Tramo(n, n), Lengua::Castellano, 5)),
        );
        let t = de_doce(piezas);
        let tengo: BTreeSet<u32> = (1..=10).collect();
        let plan = t.plan(Lengua::Castellano, &tengo).expect("faltan dos");
        let mut copias = plan.copias.clone();
        copias.sort_unstable();
        assert_eq!(copias, [11, 12]);
        assert!(!plan.repite);
        assert_eq!(t.plan(Lengua::Castellano, &(1..=12).collect()), None);
    }

    #[test]
    fn varias_temporadas_solo_si_no_hay_otra_cosa_y_se_dice() {
        let mut largo = pieza(9, Alcance::Entera, Lengua::Castellano, 99);
        largo.temporadas = 3;
        let solo = de_doce(vec![largo.clone()]);
        assert!(solo.plan(Lengua::Castellano, &NADA).expect("hay").de_mas);
        let t = de_doce(vec![
            largo,
            pieza(1, Alcance::Entera, Lengua::Castellano, 1),
        ]);
        let plan = t.plan(Lengua::Castellano, &NADA).expect("hay");
        assert_eq!((plan.copias, plan.de_mas), (vec![1], false));
    }

    #[test]
    fn un_paquete_de_antes_del_final_no_trae_el_final() {
        let episodios: Vec<Episodio> = (1..=12)
            .map(|n| Episodio {
                numero: n,
                fecha: format!("2025-11-{n:02}"),
                titulo: String::new(),
            })
            .collect();
        let mut p = pieza(1, Alcance::Entera, Lengua::NoDice, 1);
        p.publicada = Some("2025-11-06".to_owned());
        let mut t = de_doce(vec![p]);
        t.ajustar(&episodios);
        assert_eq!(t.piezas[0].alcance, Alcance::Tramo(1, 6));
        assert_eq!(t.hay(Lengua::NoDice), Some(Hay::Parte(6, 12)));
    }

    #[test]
    fn sin_datos_no_se_dice_completa() {
        let t = Temporada {
            numero: 2,
            piezas: vec![pieza(1, Alcance::Entera, Lengua::Latino, 1)],
            ..Temporada::default()
        };
        assert_eq!(t.hay(Lengua::Latino), Some(Hay::Paquete));
        assert_eq!(t.hay(Lengua::Castellano), None);
        assert_eq!(
            t.plan(Lengua::Latino, &NADA).expect("el paquete").copias,
            [1]
        );
    }

    #[test]
    fn lo_pedido_manda_aunque_este_a_medias() {
        let t = de_doce(vec![
            pieza(1, Alcance::Entera, Lengua::DobleAudio, 90),
            pieza(2, Alcance::Tramo(1, 3), Lengua::Castellano, 10),
        ]);
        assert_eq!(
            t.mejor_lengua(&[Lengua::Castellano]),
            Some(Lengua::Castellano)
        );
        assert_eq!(t.mejor_lengua(&[]), Some(Lengua::DobleAudio));
        assert_eq!(t.mejor_lengua(&[Lengua::Latino]), Some(Lengua::DobleAudio));
    }

    /// Un paquete con la temporada entera, sin constar cuántos episodios son, salía con los doce «sin encontrar» y su botón al
    /// lado.
    #[test]
    fn un_paquete_entero_trae_los_que_se_sabe_que_hay() {
        let t = Temporada {
            numero: 2,
            piezas: vec![
                pieza(0, Alcance::Entera, Lengua::DobleAudio, 50),
                pieza(1, Alcance::Tramo(12, 12), Lengua::Ingles, 10),
            ],
            ..Temporada::default()
        };
        let hay = t.por_episodio(Lengua::DobleAudio);
        assert_eq!(hay.len(), 12);
        assert!(hay.values().all(|(copia, suelto)| *copia == 0 && !suelto));
        // En el otro idioma sigue habiendo solo el que hay.
        assert_eq!(
            t.por_episodio(Lengua::Ingles)
                .into_keys()
                .collect::<Vec<_>>(),
            [12]
        );
    }
}
