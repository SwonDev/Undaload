//! Cuántos torrents terminados se comparten a la vez, y a cuál le toca. Los que no caben esperan parados, y el que nadie
//! pide le deja su sitio a otro.

use std::collections::{HashMap, HashSet};
use std::sync::{MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::EngineManager;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::fallos::HaFallado as _;
use crate::store::Store;

/// Lo que se espera a que alguien pida algo de uno antes de darle el turno a otro.
const SIN_PEDIDOS: Duration = Duration::from_secs(30 * 60);

/// Los que se retoman en una vuelta, como mucho: con cientos, la lista tardaría en salir.
const DE_UNA_VEZ: usize = 20;

/// Cómo está uno de los terminados.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Esta {
    Compartiendo,
    Parado,
    /// Se comprueba, o aún no se sabe.
    Ocupado,
    /// Ya no está entero, o llegó a lo que se eligió para dejar de compartirlo.
    Fuera,
}

struct Uno<'a> {
    id: &'a str,
    esta: Esta,
    /// Lo comparte la persona: cuenta, pero no se para.
    propio: bool,
    subida: u64,
    subido: u64,
    /// Cuántas veces ha devuelto lo que ocupa.
    veces: f64,
}

/// Quién comparte y quién espera.
#[derive(Debug, Default)]
pub(super) struct PorTurnos {
    tope: Option<usize>,
    /// Los que esperan, el siguiente delante.
    esperan: Vec<String>,
    /// Cuánto había subido cada uno la última vez que se le pidió algo, y cuándo fue.
    pedidos: HashMap<String, (u64, Instant)>,
}

/// Lo que toca hacer en esta vuelta.
#[derive(Debug, Default, PartialEq, Eq)]
struct Cambios {
    parar: Vec<String>,
    seguir: Vec<String>,
}

impl PorTurnos {
    pub(super) fn guardados(store: &Store) -> Self {
        Self {
            esperan: store.los_que_esperan_para_compartirse().unwrap_or_default(),
            ..Self::default()
        }
    }

    fn decidir(&mut self, todos: &[Uno], ahora: Instant) -> Cambios {
        let esta: HashMap<&str, Esta> = todos.iter().map(|u| (u.id, u.esta)).collect();
        // Si la persona lo ha puesto en marcha, ya no espera.
        self.esperan.retain(|id| {
            let como = esta.get(id.as_str());
            como.is_none_or(|e| matches!(e, Esta::Parado | Esta::Ocupado))
        });
        let listo = |id: &String| esta.get(id.as_str()) == Some(&Esta::Parado);
        let siguientes = |esperan: &[String], n: usize| -> Vec<String> {
            esperan
                .iter()
                .filter(|id| listo(id))
                .take(n)
                .cloned()
                .collect()
        };
        let Some(tope) = self.tope else {
            self.pedidos.clear();
            return Cambios {
                seguir: siguientes(&self.esperan, DE_UNA_VEZ),
                ..Cambios::default()
            };
        };
        let comparten: Vec<&Uno> = todos
            .iter()
            .filter(|u| u.esta == Esta::Compartiendo)
            .collect();
        let siguen: HashSet<&str> = comparten.iter().map(|u| u.id).collect();
        self.pedidos.retain(|id, _| siguen.contains(id.as_str()));
        for u in &comparten {
            let suyo = self
                .pedidos
                .entry(u.id.to_owned())
                .or_insert((u.subido, ahora));
            if suyo.0 != u.subido {
                *suyo = (u.subido, ahora);
            }
        }
        let pedido = |u: &Uno| self.pedidos.get(u.id).map_or(ahora, |(_, cuando)| *cuando);
        // Primero el que hace más que nadie pide; si van igual, el que menos da ahora y el que más ha dado ya.
        let mut ceden: Vec<&Uno> = comparten.iter().copied().filter(|u| !u.propio).collect();
        ceden.sort_by(|a, b| {
            pedido(a)
                .cmp(&pedido(b))
                .then(a.subida.cmp(&b.subida))
                .then(b.veces.total_cmp(&a.veces))
        });
        if comparten.len() > tope {
            let sobran = comparten.len() - tope;
            return Cambios {
                parar: ceden.iter().take(sobran).map(|u| u.id.to_owned()).collect(),
                ..Cambios::default()
            };
        }
        let libres = tope - comparten.len();
        if libres > 0 {
            return Cambios {
                seguir: siguientes(&self.esperan, libres.min(DE_UNA_VEZ)),
                ..Cambios::default()
            };
        }
        // Todos los sitios cogidos: de uno en uno, el que nadie pide se lo deja al que más lleva esperando.
        let nadie_lo_pide = |u: &&&Uno| ahora.saturating_duration_since(pedido(u)) >= SIN_PEDIDOS;
        match (
            ceden.first().filter(nadie_lo_pide),
            siguientes(&self.esperan, 1),
        ) {
            (Some(u), seguir) if !seguir.is_empty() => Cambios {
                parar: vec![u.id.to_owned()],
                seguir,
            },
            _ => Cambios::default(),
        }
    }
}

impl EngineManager {
    fn por_turnos(&self) -> MutexGuard<'_, PorTurnos> {
        self.inner
            .por_turnos
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Cuántos torrents terminados se comparten a la vez, como mucho; nada es todos. Los de la persona cuentan, pero no
    /// se paran.
    pub fn comparten_a_la_vez(&self, tope: Option<u32>) {
        self.por_turnos().tope = tope.map(|n| n.max(1) as usize);
    }

    /// Los que esperan su turno para compartirse.
    pub(super) fn esperan_para_compartirse(&self) -> HashSet<String> {
        self.por_turnos().esperan.iter().cloned().collect()
    }

    /// Deja de esperar: la persona ha decidido otra cosa, o ya no está.
    pub(super) fn ya_no_espera_turno(&self, infohash: &str) {
        let esperan = {
            let mut turnos = self.por_turnos();
            let antes = turnos.esperan.len();
            turnos.esperan.retain(|id| id != infohash);
            if turnos.esperan.len() == antes {
                return;
            }
            turnos.esperan.clone()
        };
        // Si no se puede guardar, lo hace la vuelta siguiente.
        let _ = self.inner.store.guardar_los_que_esperan(&esperan);
    }

    /// Para los que sobran y da el turno a los que esperan.
    pub(super) async fn dar_turno_para_compartir(
        &self,
        filas: &mut [Transferencia],
        fallos: &mut Vec<(EngineKind, String)>,
    ) {
        {
            let turnos = self.por_turnos();
            if turnos.tope.is_none() && turnos.esperan.is_empty() || self.rqbit_actual().is_none() {
                return;
            }
        }
        let ajustes = self.inner.store.todos_ajustes().unwrap_or_default();
        let (antes, cambios) = {
            let mut turnos = self.por_turnos();
            let antes = turnos.esperan.clone();
            let esperaba: HashSet<&String> = antes.iter().collect();
            let todos: Vec<Uno> = filas
                .iter()
                .filter(|f| f.motor == EngineKind::Rqbit)
                .map(|f| {
                    let suyos = ajustes.get(&f.infohash);
                    let subido = f.subido.unwrap_or_default();
                    let esta = if f.comprobando {
                        Esta::Ocupado
                    } else if f.estado == EstadoDescarga::Completada {
                        Esta::Compartiendo
                    } else if !f.terminada()
                        || esperaba.contains(&f.infohash)
                            && self.ya_ha_compartido_bastante(f, suyos)
                    {
                        Esta::Fuera
                    } else {
                        Esta::Parado
                    };
                    // Si no se puede saber, no se para.
                    let propio = esta == Esta::Compartiendo
                        && self
                            .inner
                            .store
                            .es_compartido_propio(&f.infohash)
                            .unwrap_or(true);
                    let total = suyos.map_or(0, |a| a.subido).max(subido);
                    Uno {
                        id: &f.infohash,
                        esta,
                        propio,
                        subida: f.subida.unwrap_or_default(),
                        subido,
                        veces: total as f64 / f.tamano.unwrap_or_default().max(1) as f64,
                    }
                })
                .collect();
            let cambios = turnos.decidir(&todos, Instant::now());
            turnos.esperan.extend(cambios.parar.iter().cloned());
            (antes, cambios)
        };
        // Antes de pararlos: si la app se cierra a medias, tienen que seguir solos al volver.
        self.apuntar_los_que_esperan(&antes);
        for id in &cambios.parar {
            match self.pausar_en_motor(id).await {
                Ok(()) => poner(filas, id, EstadoDescarga::Pausada),
                Err(e) => {
                    self.ya_no_espera_turno(id);
                    fallos.push((
                        EngineKind::Rqbit,
                        format!(
                            "No se pudo parar un torrent para compartir otro: {}",
                            crate::fallos::causa(&e)
                        ),
                    ));
                }
            }
        }
        for id in &cambios.seguir {
            // El que no se puede retomar no vuelve a pedir turno: su ficha dice que no se comparte.
            let sigue = self.retomar_en_motor(id).await.is_ok();
            self.ya_no_espera_turno(id);
            if sigue {
                poner(filas, id, EstadoDescarga::Completada);
            }
        }
    }

    fn apuntar_los_que_esperan(&self, antes: &[String]) {
        let ahora = self.por_turnos().esperan.clone();
        if ahora != antes {
            // Los turnos siguen con lo que hay en memoria: solo se notaría al volver a abrir la app.
            let _ = self
                .inner
                .store
                .guardar_los_que_esperan(&ahora)
                .ha_fallado("compartir");
        }
    }
}

fn poner(filas: &mut [Transferencia], id: &str, estado: EstadoDescarga) {
    if let Some(f) = filas.iter_mut().find(|f| f.infohash == id) {
        f.estado = estado;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uno(id: &str, esta: Esta, subido: u64) -> Uno<'_> {
        Uno {
            id,
            esta,
            propio: false,
            subida: 0,
            subido,
            veces: subido as f64,
        }
    }

    fn con(tope: Option<usize>, esperan: &[&str]) -> PorTurnos {
        PorTurnos {
            tope,
            esperan: esperan.iter().map(|&e| e.to_owned()).collect(),
            ..PorTurnos::default()
        }
    }

    use Esta::{Compartiendo, Fuera, Ocupado, Parado};

    #[test]
    fn paran_los_que_sobran_y_lo_de_la_persona_no() {
        let hoy = Instant::now();
        let mut t = con(Some(2), &[]);
        let mut todos = [
            uno("a", Compartiendo, 9),
            uno("b", Compartiendo, 1),
            uno("c", Compartiendo, 5),
        ];
        assert_eq!(t.decidir(&todos, hoy).parar, ["a"], "el que más ha dado");
        todos[0].propio = true;
        assert_eq!(t.decidir(&todos, hoy).parar, ["c"], "lo suyo no se para");
        // Uno que suelta datos ahora mismo se queda antes que otro que no.
        todos[2].subida = 1_000;
        assert_eq!(t.decidir(&todos, hoy).parar, ["b"]);
        let mut sin = con(None, &[]);
        assert_eq!(
            sin.decidir(&todos, hoy),
            Cambios::default(),
            "de fábrica, todos"
        );
    }

    #[test]
    fn el_que_nadie_pide_deja_su_sitio() {
        let hoy = Instant::now();
        let luego = hoy + SIN_PEDIDOS;
        let mut t = con(Some(1), &["b", "c"]);
        let todos = |subido| {
            [
                uno("a", Compartiendo, subido),
                uno("b", Parado, 0),
                uno("c", Parado, 0),
            ]
        };
        assert_eq!(t.decidir(&todos(5), hoy), Cambios::default());
        assert_eq!(
            t.decidir(&todos(9), luego),
            Cambios::default(),
            "se lo acaban de pedir"
        );
        let toca = t.decidir(&todos(9), luego + SIN_PEDIDOS);
        assert_eq!(
            (toca.parar, toca.seguir),
            (vec!["a".to_owned()], vec!["b".to_owned()])
        );
    }

    #[test]
    fn los_que_esperan_siguen_al_haber_sitio_y_solo_ellos() {
        let hoy = Instant::now();
        // «d» lo paró la persona: no espera a nada.
        let todos = [
            uno("a", Ocupado, 0),
            uno("b", Parado, 0),
            uno("c", Fuera, 0),
            uno("d", Parado, 0),
        ];
        let mut t = con(Some(3), &["a", "c", "b"]);
        assert_eq!(t.decidir(&todos, hoy).seguir, ["b"]);
        assert_eq!(
            t.esperan,
            ["a", "b"],
            "el que ya ha dado bastante no espera"
        );
        // Sin tope, siguen todos los que esperaban.
        let mut sin = con(None, &["b"]);
        assert_eq!(sin.decidir(&todos, hoy).seguir, ["b"]);
        // Puesto en marcha a mano, ya no espera.
        let mut t = con(Some(1), &["b"]);
        t.decidir(&[uno("b", Compartiendo, 0)], hoy);
        assert!(t.esperan.is_empty());
    }

    #[test]
    fn los_que_esperan_siguen_esperando_al_volver_a_abrir() {
        let store = Store::en_memoria().expect("base");
        let orden = ["z".to_owned(), "a".to_owned()];
        store.guardar_los_que_esperan(&orden).expect("guardar");
        assert_eq!(PorTurnos::guardados(&store).esperan, orden);
        store.quitar("z").expect("quitar");
        assert_eq!(PorTurnos::guardados(&store).esperan, ["a"]);
    }
}
