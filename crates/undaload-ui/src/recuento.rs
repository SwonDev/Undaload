//! Cuánta gente comparte cada resultado, de verdad. Una web da el número que tenía cuando miró, que puede ser de hace
//! meses: de los torrents que se ven en la lista se pregunta a los rastreadores, y se enseña el de ahora. En privado no se
//! pregunta: habría que decirle a otros qué se está mirando.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::time::{Duration, Instant};

use undaload_engines::manager::{PorContar, Recuento};
use undaload_sources::hash::InfoHash;

use crate::agrupar::Linea;
use crate::runtime::Evento;
use crate::state::{Resultado, State};

/// Lo que se espera desde que se ven unas filas: pasando deprisa no se pregunta por todas.
const CALMA: Duration = Duration::from_millis(600);
/// Entre una tanda y otra. Hay rastreadores que dejan de contestar a quien pregunta mucho.
const ENTRE_TANDAS: Duration = Duration::from_secs(2);
/// Por cuántos se pregunta de una vez, y en toda la búsqueda.
const DE_UNA_VEZ: usize = 50;
const TOPE: usize = 400;
/// Lo que tarda como mucho en cambiar una cifra a la vista. Pasado, sale ya puesta.
const CAMBIANDO: Duration = Duration::from_secs(1);
/// De cada obra, por cuántas de sus copias.
const COPIAS: usize = 6;

/// De dónde sale el número de gente de un resultado.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cuenta {
    /// De su fuente, y aún no se ha mirado si es verdad.
    #[default]
    SinMirar,
    /// De su fuente, y no se ha podido comprobar.
    SegunLaWeb,
    /// Lo han dicho los rastreadores en ese momento. `decia`: lo que ponía la fuente.
    Comprobada { decia: Option<u64>, cuando: i64 },
}

/// Lo que se lleva preguntado en una búsqueda.
#[derive(Clone, Debug, Default)]
pub struct Recuentos {
    /// Por los que ya se ha preguntado, o se va a preguntar.
    pedidos: HashSet<String>,
    esperan: Vec<PorContar>,
    en_marcha: bool,
    tandas: u32,
    /// Los que acaban de llegar, y cuándo: su cifra cambia a la vista.
    llegan: HashSet<String>,
    llegaron: Option<Instant>,
}

/// «unos 412». Es lo que consta, y una parte ya se habrá ido; con muy pocos se dice el número.
pub fn unos(n: u64) -> String {
    let cuantos = crate::formato::cantidad(n);
    if n < 5 {
        cuantos
    } else {
        tf!("unos {cuantos}")
    }
}

/// La huella con la que se pregunta por él; nada si no es un torrent o no se conoce.
fn huella(r: &Resultado) -> Option<String> {
    r.hit.infohash.as_ref().map(InfoHash::to_hex)
}

fn por_contar(r: &Resultado) -> Option<PorContar> {
    if r.hit.private {
        return None;
    }
    let del_enlace = r
        .hit
        .magnet
        .as_deref()
        .and_then(undaload_sources::magnet::parse_magnet)
        .map(|m| m.trackers)
        .unwrap_or_default();
    Some(PorContar {
        infohash: huella(r)?,
        rastreadores: undaload_sources::magnet::merge_trackers(&r.hit.trackers, &del_enlace),
    })
}

impl Resultado {
    /// Pone los que lo comparten ahora.
    fn contar(&mut self, ahora: Recuento) {
        let decia = match self.gente {
            Cuenta::Comprobada { decia, .. } => decia,
            _ => self.hit.seeders,
        };
        let cuando = ahora.cuando;
        self.gente = Cuenta::Comprobada { decia, cuando };
        self.hit.seeders = Some(ahora.semillas.into());
        self.hit.leechers = Some(ahora.otros.into());
    }

    /// Al juntar dos copias del mismo torrent se queda la cuenta mayor; pero si la de una está comprobada, vale esa.
    /// `mia`: la que tenía antes de juntarlas.
    pub(crate) fn quedarse_la_comprobada(&mut self, mia: Option<u64>, otro: &Self) {
        if self.hit.infohash.is_none() || self.hit.infohash != otro.hit.infohash {
            return;
        }
        if matches!(self.gente, Cuenta::Comprobada { .. }) {
            self.hit.seeders = mia;
        } else if matches!(otro.gente, Cuenta::Comprobada { .. }) {
            (self.gente, self.hit.seeders) = (otro.gente, otro.hit.seeders);
        }
    }

    /// ¿El número es de la web y no se ha podido comprobar?
    pub fn segun_la_web(&self) -> bool {
        self.gente == Cuenta::SegunLaWeb && self.hit.seeders.is_some()
    }

    /// Cuántos, en una frase: «unos 412» si lo han dicho los rastreadores.
    pub fn cuantos(&self, n: u64) -> String {
        match self.gente {
            Cuenta::Comprobada { .. } => unos(n),
            _ => crate::formato::cantidad(n),
        }
    }

    /// Lo que se añade detrás del número cuando no está comprobado: «18 según la web».
    pub fn y_segun_quien(&self, cuantos: String) -> String {
        if self.segun_la_web() {
            tf!("{cuantos} según la web")
        } else {
            cuantos
        }
    }

    /// De cuándo es el número, para quien lo señala.
    pub fn de_cuando_es_la_cuenta(&self) -> Option<String> {
        match self.gente {
            Cuenta::SinMirar => None,
            Cuenta::SegunLaWeb => {
                self.hit.seeders?;
                Some(t!("Según la web; no se ha podido comprobar").to_owned())
            }
            Cuenta::Comprobada { decia, cuando } => {
                let hora = crate::formato::dia_y_hora(cuando).1;
                Some(match decia {
                    Some(n) if Some(n) != self.hit.seeders => tf!(
                        "Preguntado a las {hora}; la web decía {}",
                        crate::formato::cantidad(n)
                    ),
                    _ => tf!("Preguntado a las {hora}"),
                })
            }
        }
    }
}

/// Se ven estas líneas: se pregunta por las que falten. Dice si hay que volver a pintar.
pub(crate) fn al_ver(s: &mut State, lineas: Range<usize>) -> bool {
    // Al desarrollar no se habla con ningún rastreador: decir que no se ha podido comprobar no sería verdad.
    if undaload_sistema::desarrollo::solo_en_este_mac() {
        return false;
    }
    let Some(b) = &s.busqueda else { return false };
    let privada = b.privada || s.preferencias.privada;
    if !privada && b.recuentos.pedidos.len() >= TOPE {
        return false;
    }
    let mut vistos: Vec<usize> = Vec::new();
    for linea in s
        .lineas
        .get(acotar(lineas, s.lineas.len()))
        .unwrap_or_default()
    {
        match linea {
            Linea::Obra(g) => {
                if let Some(obra) = s.grupos.get(*g) {
                    vistos.push(obra.recomendada);
                    vistos.extend(obra.copias.iter().take(COPIAS));
                }
            }
            Linea::Copia(_, i) => vistos.push(*i),
            _ => {}
        }
    }
    let nuevos: Vec<Resultado> = vistos
        .into_iter()
        .filter_map(|i| s.resultados.get(i))
        .filter(|r| r.gente == Cuenta::SinMirar)
        .filter(|r| r.hit.seeders.is_some() || huella(r).is_some())
        .filter(|r| huella(r).is_none_or(|h| !b.recuentos.pedidos.contains(&h)))
        .cloned()
        .collect();
    pedir(s, &nuevos, privada)
}

fn acotar(lineas: Range<usize>, cuantas: usize) -> Range<usize> {
    let fin = lineas.end.min(cuantas);
    lineas.start.min(fin)..fin
}

/// Pregunta por esos, o deja dicho que su número es de la web si por alguno no se puede.
fn pedir(s: &mut State, nuevos: &[Resultado], privada: bool) -> bool {
    let mut sin_poder = HashSet::new();
    if let Some(b) = &mut s.busqueda {
        for r in nuevos {
            let suyo = por_contar(r).filter(|_| !privada);
            // En eD2k lo dice la propia red, y al momento.
            let de_la_red = r.hit.source == undaload_sources::source::SourceKind::Ed2k;
            match suyo {
                Some(uno) => {
                    if b.recuentos.pedidos.insert(uno.infohash.clone()) {
                        b.recuentos.esperan.push(uno);
                    }
                }
                None if de_la_red => {}
                None => {
                    sin_poder.insert(r.clave());
                }
            }
        }
    }
    let alguno = !sin_poder.is_empty();
    if alguno {
        en_todos(s, |r| {
            if sin_poder.contains(&r.clave()) && r.gente == Cuenta::SinMirar {
                r.gente = Cuenta::SegunLaWeb;
            }
        });
    }
    seguir(s);
    alguno
}

/// Pregunta por la siguiente tanda, si no hay otra en marcha.
fn seguir(s: &mut State) {
    let Some(b) = &mut s.busqueda else { return };
    let recuentos = &mut b.recuentos;
    if recuentos.en_marcha || recuentos.esperan.is_empty() {
        return;
    }
    recuentos.en_marcha = true;
    let calma = if recuentos.tandas == 0 {
        CALMA
    } else {
        ENTRE_TANDAS
    };
    recuentos.tandas += 1;
    let id = b.id;
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        tokio::time::sleep(calma).await;
        buzon.enviar(Evento::Contar(id));
    });
}

/// Ha pasado la calma: salen las que se hayan juntado.
pub(crate) fn salir(s: &mut State, id: u64) {
    let Some(b) = s.busqueda.as_mut().filter(|b| b.id == id) else {
        return;
    };
    let esperan = &mut b.recuentos.esperan;
    let tanda: Vec<PorContar> = esperan.drain(..esperan.len().min(DE_UNA_VEZ)).collect();
    let (buzon, motores) = (s.entorno.buzon(), s.entorno.motores());
    s.entorno.lanzar(async move {
        let ya = |contados: &HashMap<String, Recuento>| {
            buzon.enviar(Evento::Contados {
                busqueda: id,
                preguntados: None,
                contados: contados.clone(),
            });
        };
        let contados = motores.contar_gente(&tanda, ya).await;
        let preguntados = Some(tanda.into_iter().map(|p| p.infohash).collect());
        buzon.enviar(Evento::Contados {
            busqueda: id,
            preguntados,
            contados,
        });
    });
}

/// Llega lo que han dicho los rastreadores. Sin `preguntados`, la tanda sigue: hasta que acabe no sale otra.
pub(crate) fn recibir(
    s: &mut State,
    id: u64,
    preguntados: Option<&HashSet<String>>,
    contados: &HashMap<String, Recuento>,
) {
    let Some(b) = s.busqueda.as_mut().filter(|b| b.id == id) else {
        return;
    };
    let Some(preguntados) = preguntados else {
        poner(s, &HashSet::new(), contados);
        return;
    };
    b.recuentos.en_marcha = false;
    poner(s, preguntados, contados);
    seguir(s);
}

/// Apunta los de ahora en todo lo que se enseña. De los `preguntados` que no están en `contados` no se ha podido saber.
pub(crate) fn poner(
    s: &mut State,
    preguntados: &HashSet<String>,
    contados: &HashMap<String, Recuento>,
) {
    en_todos(s, |r| {
        let Some(h) = huella(r) else { return };
        match contados.get(&h) {
            Some(ahora) => r.contar(*ahora),
            None if r.gente == Cuenta::SinMirar && preguntados.contains(&h) => {
                r.gente = Cuenta::SegunLaWeb;
            }
            None => {}
        }
    });
    let Some(b) = &mut s.busqueda else { return };
    if contados.is_empty() {
        return;
    }
    b.recuentos.llegan = contados.keys().cloned().collect();
    b.recuentos.llegaron = Some(Instant::now());
    // Ya se está mirando: cambian las cifras y ninguna fila de sitio. Al pedir otro orden valdrán las de ahora.
    if b.fijas.is_empty() && !b.sujeta {
        s.marcar_reordenar();
    }
}

/// ¿Está cambiando ahora mismo la cifra de este, a la vista?
pub(crate) fn acaba_de_cambiar(s: &State, r: &Resultado) -> bool {
    s.busqueda.as_ref().is_some_and(|b| {
        let hace_poco = b
            .recuentos
            .llegaron
            .is_some_and(|c| c.elapsed() < CAMBIANDO);
        hace_poco && huella(r).is_some_and(|h| b.recuentos.llegan.contains(&h))
    })
}

/// En lo recibido, para que valga al volver a ordenar, y en lo que ya se está viendo.
fn en_todos(s: &mut State, mut hacer: impl FnMut(&mut Resultado)) {
    if let Some(b) = &mut s.busqueda {
        b.brutos.iter_mut().for_each(&mut hacer);
        b.de_otra.iter_mut().for_each(&mut hacer);
    }
    s.resultados.iter_mut().for_each(&mut hacer);
    if let Some(r) = &mut s.abierto {
        hacer(r);
    }
}

/// Las demás copias de lo mismo que daba la búsqueda, en su orden.
pub(crate) fn otras_copias(s: &State, r: &Resultado) -> Vec<Resultado> {
    let suya = crate::agrupar::clave_de(r);
    let Some(obra) = s.grupos.iter().find(|g| g.clave == suya && !g.van_todas()) else {
        return Vec::new();
    };
    obra.copias
        .iter()
        .filter_map(|&i| s.resultados.get(i))
        .filter(|o| o.hit.infohash.is_some() && o.hit.infohash != r.hit.infohash)
        .filter(|o| o.aviso.is_none() && o.descargable() && o.hit.idioma == r.hit.idioma)
        .take(DE_UNA_VEZ)
        .cloned()
        .collect()
}

/// La que más gente tiene ahora, de verdad. Sin comprobar no se ofrece ninguna.
pub(crate) fn la_mejor(
    otras: &[Resultado],
    contados: &HashMap<String, Recuento>,
) -> Option<Resultado> {
    let (mejor, cuantos) = otras
        .iter()
        .filter_map(|r| Some((r, *contados.get(&huella(r)?)?)))
        .filter(|(_, c)| c.semillas > 0)
        // Con la misma gente, la que iba delante en la lista.
        .rev()
        .max_by_key(|(_, c)| c.semillas)?;
    let mut mejor = mejor.clone();
    mejor.contar(cuantos);
    Some(mejor)
}

/// Por las que se pregunta para ofrecer otra copia.
pub(crate) fn de_las_otras(otras: &[Resultado]) -> Vec<PorContar> {
    otras.iter().filter_map(por_contar).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Busqueda;

    #[test]
    fn hasta_que_no_acaba_una_tanda_no_sale_otra() {
        let espera = |n: u8| PorContar {
            infohash: format!("{n:040x}"),
            rastreadores: Vec::new(),
        };
        let recuentos = Recuentos {
            esperan: vec![espera(1), espera(2)],
            en_marcha: true,
            tandas: 1,
            ..Recuentos::default()
        };
        let mut s = State {
            busqueda: Some(Busqueda {
                id: 7,
                recuentos,
                ..Busqueda::default()
            }),
            ..State::default()
        };
        let tandas = |s: &State| s.busqueda.as_ref().expect("busca").recuentos.tandas;
        let nada = HashMap::new();
        // Contestan dos rastreadores, y faltan otros.
        recibir(&mut s, 7, None, &nada);
        recibir(&mut s, 7, None, &nada);
        assert_eq!(tandas(&s), 1, "la primera sigue");
        let preguntados = HashSet::from([espera(3).infohash]);
        recibir(&mut s, 7, Some(&preguntados), &nada);
        assert_eq!(tandas(&s), 2, "ha acabado: sale la siguiente");
        recibir(&mut s, 7, None, &nada);
        assert_eq!(tandas(&s), 2);
    }
}
