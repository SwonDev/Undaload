//! Cuántas bajan a la vez entre todos los motores, en qué orden esperan las demás y a qué horas se baja.
//!
//! Hay una sola cola. Lo que no le toca a una descarga de una web o a un vídeo también espera en ella,
//! parado en su motor; dentro de cada motor solo aguarda lo que ya tiene sitio y depende de un servidor.

use std::collections::{HashMap, HashSet};
use std::sync::{MutexGuard, PoisonError};

use super::{ColaEstado, EngineManager};
use crate::Result;
use crate::control::{Horario, bloquear_control};
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};

/// Cuántas bajan a la vez.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ALaVez {
    /// Las que convienen: cinco, y de ellas las grandes de webs y los vídeos de menos en menos.
    #[default]
    Automatico,
    /// Tantas, sean lo que sean.
    Fijas(u32),
    /// Sin esperar turno.
    Todas,
}

impl ALaVez {
    /// Las que van en automático.
    pub const DE_SERIE: u32 = 5;

    fn maximo(self) -> Option<u32> {
        match self {
            Self::Automatico => Some(Self::DE_SERIE),
            Self::Fijas(n) => Some(n.max(1)),
            Self::Todas => None,
        }
    }
}

impl ColaEstado {
    /// Cuántas pueden bajar ahora; nada es que no hay tope.
    pub(super) fn caben(&self) -> Option<u32> {
        if self.cerrado { Some(0) } else { self.maximo }
    }

    /// Pone unas cuantas las primeras, en el orden en que vienen.
    pub(super) fn poner_delante(&mut self, ids: &[String]) {
        let nuevas: HashSet<&String> = ids.iter().collect();
        self.orden.retain(|h| !nuevas.contains(h));
        self.orden.splice(0..0, ids.iter().cloned());
    }
}

impl EngineManager {
    pub(super) fn cola(&self) -> MutexGuard<'_, ColaEstado> {
        self.inner
            .cola
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Fija cuántas bajan a la vez. Si ahora son más, en la vuelta siguiente vuelven a la cola las que menos
    /// llevan, por delante de las que esperaban.
    pub fn a_la_vez(&self, cuantas: ALaVez) {
        {
            let mut cola = self.cola();
            let maximo = cuantas.maximo();
            cola.recortar |= match (cola.maximo, maximo) {
                (Some(antes), Some(ahora)) => ahora < antes,
                (None, Some(_)) => true,
                (_, None) => false,
            };
            cola.maximo = maximo;
            cola.a_la_vez = cuantas;
        }
        self.a_la_vez_en_los_suyos();
    }

    /// Las descargas de webs y los vídeos tienen además su propio tope: que no sea menor que el elegido.
    pub(super) fn a_la_vez_en_los_suyos(&self) {
        let cuantas = match self.cola().a_la_vez {
            ALaVez::Automatico => None,
            ALaVez::Fijas(n) => Some(n.max(1) as usize),
            ALaVez::Todas => Some(usize::MAX),
        };
        if let Some(directas) = self.directas_instancia() {
            directas.a_la_vez(cuantas);
        }
        if let Some(videos) = self.videos_instancia() {
            videos.a_la_vez(cuantas);
        }
    }

    /// A qué horas se baja; nada es a cualquiera. Fuera de ellas lo que baja vuelve a la cola y nada empieza,
    /// salvo lo que se ponga en marcha a mano. Compartir sigue.
    pub fn horas_de_bajar(&self, horas: Option<Horario>) {
        bloquear_control(&self.inner.control_vel).fijar_horas_de_bajar(horas);
        self.mirar_la_hora();
        self.recoger_si_es_tarde();
    }

    /// ¿Es una hora a la que la persona no quiere que se baje nada?
    #[must_use]
    pub fn fuera_de_hora(&self) -> bool {
        self.cola().cerrado
    }

    /// Mira si ha cambiado lo que toca a esta hora.
    pub(super) fn mirar_la_hora(&self) {
        let cerrado = bloquear_control(&self.inner.control_vel).cerrado();
        let mut cola = self.cola();
        cola.cerrado = cerrado;
        if !cerrado {
            cola.fuera_de_hora.clear();
        }
    }

    /// Fuera de hora, lo que iba a retomar por su cuenta un motor recién abierto pasa a la cola antes de que
    /// empiece.
    pub(super) fn recoger_si_es_tarde(&self) {
        if !self.cola().cerrado {
            return;
        }
        let ids = self.esperan_en_los_suyos();
        self.a_la_de_todos(&ids);
        self.cola().poner_delante(&ids);
    }

    /// Lo que aguarda dentro de las descargas de webs y de los vídeos.
    fn esperan_en_los_suyos(&self) -> Vec<String> {
        let webs = self.directas_instancia().map(|d| d.transferencias());
        let videos = self.videos_instancia().map(|v| v.transferencias());
        webs.into_iter()
            .chain(videos)
            .flatten()
            .filter(|t| t.estado == EstadoDescarga::EnCola && !self.es_emision(&t.infohash))
            .map(|t| t.infohash)
            .collect()
    }

    fn es_emision(&self, id: &str) -> bool {
        self.videos_instancia().is_some_and(|v| v.es_grabacion(id))
    }

    /// Para en su motor las que aguardan dentro de él, para que esperen en la cola de todos.
    fn a_la_de_todos(&self, ids: &[String]) {
        let suyas: HashSet<&String> = ids.iter().collect();
        for id in suyas {
            // Se paran aunque no se pueda guardar.
            if let Some(directas) = self.directas_instancia() {
                let _ = directas.pausar(id);
            }
            if let Some(videos) = self.videos_instancia() {
                let _ = videos.pausar(id);
            }
            let _ = self.anotar_estado(id, EstadoDescarga::EnCola);
        }
    }

    /// Lleva `ids`, en ese orden, delante de `delante_de`, o al final si no se dice de cuál. Solo mueve las que
    /// esperan.
    pub fn mover_en_la_cola(&self, ids: &[String], delante_de: Option<&str>) {
        let dentro: Vec<String> = {
            let nombradas: HashSet<&str> =
                ids.iter().map(String::as_str).chain(delante_de).collect();
            let cola = self.cola();
            let mut suyas = self.esperan_en_los_suyos();
            suyas.retain(|id| !cola.orden.contains(id));
            // Con una que aguarda en su motor de por medio, todas ellas tienen que esperar en la de todos.
            if suyas.iter().any(|id| nombradas.contains(id.as_str())) {
                suyas
            } else {
                Vec::new()
            }
        };
        self.a_la_de_todos(&dentro);
        {
            let mut cola = self.cola();
            let mut orden = dentro;
            orden.append(&mut cola.orden);
            cola.orden = reordenar(orden, ids, delante_de);
        }
        self.guardar_turnos();
    }

    /// Apunta en la base el orden en que esperan, si ha cambiado.
    pub(super) fn guardar_turnos(&self) {
        let orden = {
            let cola = self.cola();
            if cola.orden == cola.guardado {
                return;
            }
            cola.orden.clone()
        };
        // Si no se puede, se repite en la vuelta siguiente.
        if self.inner.store.guardar_turnos(&orden).is_ok() {
            self.cola().guardado = orden;
        }
    }

    /// Las emisiones que se están grabando. Ni esperan turno, ni se lo quitan a otras, ni se paran por la hora:
    /// lo que no se graba se pierde.
    pub(super) fn emisiones(&self, filas: &[Transferencia]) -> HashSet<String> {
        filas
            .iter()
            .filter(|f| f.motor == EngineKind::Video && self.es_emision(&f.infohash))
            .map(|f| f.infohash.clone())
            .collect()
    }

    /// Las que sobran ahora mismo: fuera de hora, todas menos las puestas a mano; al pedir menos a la vez, las
    /// que menos llevan. Vuelven a la cola por delante, la que más lleva primero.
    pub(super) fn las_que_sobran(
        cola: &mut ColaEstado,
        filas: &[Transferencia],
        emisiones: &HashSet<String>,
    ) -> Vec<String> {
        let recortar = std::mem::take(&mut cola.recortar);
        let en_cola: HashSet<&str> = cola.orden.iter().map(String::as_str).collect();
        let suya = |f: &&Transferencia| {
            matches!(f.motor, EngineKind::Directa | EngineKind::Video)
                && f.estado == EstadoDescarga::EnCola
        };
        let mut activas: Vec<&Transferencia> = filas
            .iter()
            .filter(|f| f.estado == EstadoDescarga::Descargando || cola.cerrado && suya(f))
            .filter(|f| !en_cola.contains(f.infohash.as_str()) && !emisiones.contains(&f.infohash))
            .collect();
        activas.sort_by(|a, b| b.progreso.total_cmp(&a.progreso));
        let sobran = if cola.cerrado {
            activas.retain(|f| !cola.fuera_de_hora.contains(&f.infohash));
            activas
        } else {
            match cola.maximo {
                Some(max) if recortar => activas.split_off(activas.len().min(max as usize)),
                _ => return Vec::new(),
            }
        };
        sobran.into_iter().map(|f| f.infohash.clone()).collect()
    }

    /// Pausa unas cuantas de una vez y solo después da su sitio a las que esperaban. Devuelve las que siguen en
    /// marcha.
    ///
    /// # Errors
    /// Si no se puede leer la lista.
    pub async fn pausar_varias(&self, ids: &[String]) -> Result<super::Pegas> {
        let pegas = self.parar(ids).await?;
        for _ in ids {
            self.promover_cola().await;
        }
        Ok(pegas)
    }

    /// Para `ids` sin poner en marcha ninguna otra.
    pub(super) async fn parar(&self, ids: &[String]) -> Result<super::Pegas> {
        let pedidas: HashSet<&String> = ids.iter().collect();
        // Las que esperaban ya están paradas en su motor: basta con quitarles el turno.
        let esperaban: HashSet<String> = {
            let mut cola = self.cola();
            let (suyas, demas): (Vec<String>, Vec<String>) = std::mem::take(&mut cola.orden)
                .into_iter()
                .partition(|h| pedidas.contains(h));
            cola.orden = demas;
            suyas.into_iter().collect()
        };
        let mut paradas = Vec::new();
        let mut pegas = super::Pegas::new();
        let mut suyas: Vec<_> = self
            .inner
            .store
            .listar()?
            .into_iter()
            .filter(|d| pedidas.contains(&d.infohash))
            .collect();
        // Cada motor tiene además su propia cola: antes las que esperan que las que bajan.
        suyas.sort_by_key(|d| d.estado == EstadoDescarga::Descargando);
        for d in suyas {
            let id = d.infohash;
            if !esperaban.contains(&id)
                && let Err(e) = self.pausar_en_motor(&id).await
                && self.en_marcha(&id).await != Some(false)
            {
                pegas.push((id, crate::fallos::frase(e.as_ref())));
                continue;
            }
            self.ya_no_espera_sitio(&id);
            self.ya_no_espera_turno(&id);
            paradas.push(id);
        }
        self.inner
            .store
            .anotar_estados(&paradas, EstadoDescarga::Pausada)?;
        self.guardar_turnos();
        Ok(pegas)
    }
}

/// `orden` con `ids` llevadas delante de `delante_de`, o al final.
fn reordenar(orden: Vec<String>, ids: &[String], delante_de: Option<&str>) -> Vec<String> {
    let puesto: HashMap<&str, usize> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    // Si se suelta sobre una de las que se llevan, el sitio es el de la siguiente que se queda.
    let destino = delante_de.and_then(|d| {
        let desde = orden.iter().position(|h| h == d)?;
        orden[desde..]
            .iter()
            .find(|h| !puesto.contains_key(h.as_str()))
            .cloned()
    });
    let (mut llevadas, mut quedan): (Vec<String>, Vec<String>) = orden
        .into_iter()
        .partition(|h| puesto.contains_key(h.as_str()));
    llevadas.sort_by_key(|h| puesto[h.as_str()]);
    let donde = destino
        .and_then(|d| quedan.iter().position(|h| *h == d))
        .unwrap_or(quedan.len());
    quedan.splice(donde..donde, llevadas);
    quedan
}

#[cfg(test)]
mod tests;
