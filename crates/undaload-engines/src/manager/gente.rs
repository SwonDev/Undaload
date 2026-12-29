//! La gente con la que se baja cada torrent. Al pausar o cerrar la app el motor la olvida, y hay que volver a encontrarla
//! preguntando fuera: aquí se recuerda unos días a quién se puede llamar, y al seguir se le llama lo primero.
//!
//! Y a uno que va mal con poca gente se le busca más sin que nadie lo pida, cada vez con más espera: los rastreadores no
//! tienen por qué aguantar a quien pregunta cada minuto.
//!
//! De lo que se pidió en privado y de los torrents privados no se apunta a nadie.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::EngineManager;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::fallos::HaFallado as _;
use crate::rqbit::RqbitEngine;

/// Lo que se recuerda. Después, la mayoría ya no estará en la misma dirección.
const DIAS: u64 = 3 * 24 * 60 * 60;
/// Cada cuánto se apunta con quién se está.
const CADA: Duration = Duration::from_secs(60);
/// Con esta gente o menos, y por debajo de esta velocidad, merece la pena buscar más.
const POCOS: u32 = 4;
const DESPACIO: u64 = 500_000;
/// Lo que se espera la primera vez, y como mucho.
const PRIMERA: Duration = Duration::from_secs(5 * 60);
const ULTIMA: Duration = Duration::from_secs(60 * 60);

/// A quién se podía llamar, y cuándo se apuntó, en segundos Unix.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Recordada {
    cuando: u64,
    de: Vec<SocketAddr>,
}

/// Cuándo toca buscarle más gente a uno que va mal.
#[derive(Clone, Copy, Debug)]
struct Busca {
    siguiente: Instant,
    espera: Duration,
}

#[derive(Debug, Default)]
pub(super) struct Gente {
    /// Se ha leído lo que quedó apuntado.
    leida: bool,
    de: HashMap<String, Recordada>,
    apuntada: Option<Instant>,
    /// Los que ya están en marcha: a su gente ya se la ha llamado.
    en_marcha: HashSet<String>,
    buscan: HashMap<String, Busca>,
}

impl Gente {
    fn leer(&mut self, ruta: &Path, hoy: u64) {
        if std::mem::replace(&mut self.leida, true) {
            return;
        }
        let hay = std::fs::read(ruta)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        self.de = hay.unwrap_or_default();
        self.olvidar_lo_viejo(hoy);
    }

    fn olvidar_lo_viejo(&mut self, hoy: u64) {
        self.de.retain(|_, r| hoy.saturating_sub(r.cuando) < DIAS);
    }

    /// ¿Hay que buscarle más gente ahora? `mal`: va despacio y con pocos.
    fn toca_buscar(&mut self, id: &str, mal: bool, ahora: Instant) -> bool {
        if !mal {
            self.buscan.remove(id);
            return false;
        }
        let suya = self.buscan.entry(id.to_owned()).or_insert(Busca {
            siguiente: ahora + PRIMERA,
            espera: PRIMERA,
        });
        if ahora < suya.siguiente {
            return false;
        }
        suya.espera = (suya.espera * 2).min(ULTIMA);
        suya.siguiente = ahora + suya.espera;
        true
    }
}

impl EngineManager {
    fn gente(&self) -> std::sync::MutexGuard<'_, Gente> {
        self.inner
            .gente
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn donde_la_gente(&self) -> Option<PathBuf> {
        Some(self.inner.rqbit_sesion.as_ref()?.join("gente.json"))
    }

    /// Una vuelta: llama a la gente de los que acaban de ponerse en marcha, busca más para los que van mal y apunta
    /// con quién se está.
    pub(super) fn cuidar_la_gente(&self, filas: &[Transferencia]) {
        let (Some(motor), Some(ruta)) = (self.rqbit_actual(), self.donde_la_gente()) else {
            return;
        };
        let (ahora, hoy) = (Instant::now(), super::biblioteca::ahora().unsigned_abs());
        let bajan: HashMap<&str, &Transferencia> = filas
            .iter()
            .filter(|f| {
                f.motor == EngineKind::Rqbit
                    && f.estado == EstadoDescarga::Descargando
                    && !f.comprobando
            })
            .map(|f| (f.infohash.as_str(), f))
            .collect();
        let mut gente = self.gente();
        gente.leer(&ruta, hoy);
        gente.en_marcha.retain(|id| bajan.contains_key(id.as_str()));
        gente.buscan.retain(|id, _| bajan.contains_key(id.as_str()));
        for (id, f) in &bajan {
            let conocida = gente.de.get(*id).map(|r| r.de.clone());
            // Recién seguido puede tardar un momento en poder llamar a nadie.
            if !gente.en_marcha.contains(*id)
                && motor.llamar_a(id, conocida.as_deref().unwrap_or_default())
            {
                gente.en_marcha.insert((*id).to_owned());
            }
            let mal =
                f.pares.is_some_and(|n| n <= POCOS) && f.velocidad.unwrap_or_default() < DESPACIO;
            if gente.toca_buscar(id, mal, ahora) {
                motor.buscar_mas_gente(id);
                motor.llamar_a(id, conocida.as_deref().unwrap_or_default());
            }
        }
        if gente
            .apuntada
            .is_some_and(|d| ahora.duration_since(d) < CADA)
        {
            return;
        }
        gente.apuntada = Some(ahora);
        let ids: Vec<String> = bajan.keys().map(|id| (*id).to_owned()).collect();
        if let Some(texto) = self.anotar_la_gente(&mut gente, &motor, &ids, hoy) {
            drop(gente);
            // Es un archivo pequeño, pero su disco puede estar dormido.
            tokio::task::spawn_blocking(move || {
                let _ = crate::guardado::guardar(&ruta, &texto).ha_fallado("gente");
            });
        }
    }

    /// Pone al día la de `ids`. Devuelve lo que hay que escribir, si ha cambiado algo.
    fn anotar_la_gente(
        &self,
        gente: &mut Gente,
        motor: &RqbitEngine,
        ids: &[String],
        hoy: u64,
    ) -> Option<Vec<u8>> {
        let antes = gente.de.clone();
        // Sin poder saber qué es privado no se apunta nada.
        let privadas = self.inner.store.privadas().ok()?;
        for id in ids.iter().filter(|id| !privadas.contains(*id)) {
            let de = motor.a_quien_llamar(id);
            // Si ahora no hay nadie, vale más lo que se sabía.
            if !de.is_empty() {
                gente.de.insert(id.clone(), Recordada { cuando: hoy, de });
            }
        }
        gente.de.retain(|id, _| !privadas.contains(id));
        gente.olvidar_lo_viejo(hoy);
        (gente.de != antes).then(|| serde_json::to_vec(&gente.de).unwrap_or_default())
    }

    /// Va a dejar de haber conexiones, de uno o de todos: es la última ocasión de apuntarlas.
    pub(super) fn apuntar_la_gente(&self, motor: &RqbitEngine, solo: Option<&str>) {
        let Some(ruta) = self.donde_la_gente() else {
            return;
        };
        let hoy = super::biblioteca::ahora().unsigned_abs();
        let ids = match solo {
            Some(id) => vec![id.to_owned()],
            None => motor
                .listar()
                .into_iter()
                .filter(|t| t.estado == EstadoDescarga::Descargando)
                .map(|t| t.infohash)
                .collect(),
        };
        let mut gente = self.gente();
        gente.leer(&ruta, hoy);
        if let Some(texto) = self.anotar_la_gente(&mut gente, motor, &ids, hoy) {
            let _ = crate::guardado::guardar(&ruta, &texto).ha_fallado("gente");
        }
    }

    /// Ya no está en la lista: de con quién se bajaba no queda nada.
    pub(super) fn olvidar_la_gente(&self, infohash: &str) {
        let Some(ruta) = self.donde_la_gente() else {
            return;
        };
        let mut gente = self.gente();
        gente.leer(&ruta, super::biblioteca::ahora().unsigned_abs());
        if gente.de.remove(infohash).is_some() {
            let texto = serde_json::to_vec(&gente.de).unwrap_or_default();
            let _ = crate::guardado::guardar(&ruta, &texto).ha_fallado("gente");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_busca_mas_gente_cada_vez_con_mas_espera_y_solo_si_va_mal() {
        let t0 = Instant::now();
        let min = |n: u64| t0 + Duration::from_secs(n * 60);
        let mut g = Gente::default();
        let tocan: Vec<u64> = (0..=240)
            .filter(|n| g.toca_buscar("a", true, min(*n)))
            .collect();
        assert_eq!(tocan, [5, 15, 35, 75, 135, 195]);
        // Si mejora se vuelve a empezar.
        assert!(!g.toca_buscar("a", false, min(241)));
        assert!(!g.toca_buscar("a", true, min(242)));
        assert!(g.toca_buscar("a", true, min(247)));
    }

    #[test]
    fn lo_de_hace_dias_y_lo_que_no_se_entiende_se_olvida() {
        let ruta = std::env::temp_dir().join(format!("undaload-gente-{}", std::process::id()));
        let de = |cuando| Recordada {
            cuando,
            de: vec!["203.0.113.4:51413".parse().unwrap()],
        };
        let hoy = 10 * DIAS;
        let hay = HashMap::from([
            ("nuevo".to_owned(), de(hoy - 60)),
            ("viejo".to_owned(), de(hoy - DIAS)),
        ]);
        std::fs::write(&ruta, serde_json::to_vec(&hay).unwrap()).unwrap();
        let mut g = Gente::default();
        g.leer(&ruta, hoy);
        assert_eq!(g.de.keys().collect::<Vec<_>>(), ["nuevo"]);
        std::fs::write(&ruta, b"{roto").unwrap();
        let mut g = Gente::default();
        g.leer(&ruta, hoy);
        assert!(g.de.is_empty());
        std::fs::remove_file(ruta).unwrap();
    }
}
