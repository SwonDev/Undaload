//! Quitar unas cuantas descargas de una vez. Lo que se pregunta a los motores se pregunta una vez para todas, van unas
//! cuantas a la vez, y lo que solo hace falta al final se hace al final.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use super::EngineManager;
use super::biblioteca::Hecho;
use crate::Result;
use crate::directa::EnTanda;
use crate::engine::{EngineKind, Transferencia};

/// Con más, se estorban en el disco y no acaban antes.
const A_LA_VEZ: usize = 6;

/// Lo que comparten las que se quitan juntas. La de fábrica es de una sola: pregunta cada cosa cuando le hace falta.
#[derive(Default)]
pub(super) struct Tanda {
    varias: bool,
    /// Lo que decía de cada una el motor que ha contestado.
    filas: HashMap<EngineKind, HashMap<String, Transferencia>>,
    /// La lista de las directas se escribe una vez para todas.
    directas: Option<EnTanda>,
    /// Lo que se ha llevado a la Papelera, para retirar al final las carpetas que se queden sin nada.
    movidas: Mutex<Vec<PathBuf>>,
    /// Las que se van a la Papelera a la vez.
    pub(super) se_tiran: HashSet<String>,
    /// De cada una, los archivos que se han quedado en su sitio porque otra de la lista los usa.
    se_quedan: Mutex<HashMap<String, Vec<PathBuf>>>,
}

impl Tanda {
    /// Van más detrás: lo que se hace al acabar aún no toca.
    pub(super) fn va_con_otras(&self) -> bool {
        self.varias
    }

    /// Esos archivos suyos se quedan donde están.
    pub(super) fn dejar(&self, id: &str, rutas: Vec<PathBuf>) {
        let mut todas = self
            .se_quedan
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        todas.insert(id.to_owned(), rutas);
    }

    /// Los que se han dejado de esa.
    pub(super) fn dejados(&self, id: &str) -> Vec<PathBuf> {
        let mut todas = self
            .se_quedan
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        todas.remove(id).unwrap_or_default()
    }

    /// Lo que se sabe de una sin preguntar. Nada, si a su motor hay que preguntarle.
    pub(super) fn sabida(&self, motor: EngineKind, id: &str) -> Option<Option<&Transferencia>> {
        self.filas.get(&motor).map(|suyas| suyas.get(id))
    }

    /// Lo que dice su motor de una.
    ///
    /// # Errors
    /// Si no contesta.
    pub(super) async fn fila(
        &self,
        m: &EngineManager,
        motor: EngineKind,
        id: &str,
    ) -> Result<Option<Transferencia>> {
        if let Some(suya) = self.sabida(motor, id) {
            return Ok(suya.cloned());
        }
        let filas = m.listar_de(motor).await?;
        Ok(filas.into_iter().find(|t| t.infohash == id))
    }
}

/// Una que se quita.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quitar {
    pub id: String,
    /// Con qué nombre se apunta en el diario que sus archivos van a la Papelera. Sin él, se quedan donde están.
    pub a_la_papelera: Option<String>,
}

/// Hace lo mismo con cada una, unas cuantas a la vez y en orden.
pub(super) fn a_la_vez<T, F>(cosas: Vec<T>, hacer: impl Fn(T) -> F) -> JoinSet<F::Output>
where
    F: Future<Output: Send + 'static> + Send + 'static,
{
    let turnos = Arc::new(Semaphore::new(A_LA_VEZ));
    let mut van = JoinSet::new();
    for cosa in cosas {
        let (turnos, suya) = (Arc::clone(&turnos), hacer(cosa));
        van.spawn(async move {
            // No se cierra nunca: siempre llega el turno.
            let _turno = turnos.acquire_owned().await;
            suya.await
        });
    }
    van
}

impl EngineManager {
    /// Pregunta a los motores de esas por todas ellas. Al que no contesta se le preguntará por cada una, que es quien
    /// tiene que decir por qué no se puede.
    pub(super) async fn tanda<'a>(&self, ids: impl Iterator<Item = &'a str>) -> Tanda {
        let mut motores = HashSet::new();
        let mut cuantas = 0;
        for id in ids {
            cuantas += 1;
            if let Ok(Some(d)) = self.inner.store.obtener(id) {
                motores.insert(d.motor);
            }
        }
        let mut tanda = Tanda {
            varias: cuantas > 1,
            ..Tanda::default()
        };
        if tanda.varias {
            tanda.directas = self
                .directas_instancia()
                .filter(|_| motores.contains(&EngineKind::Directa))
                .map(|d| d.quitar_en_tanda());
            for motor in motores {
                if let Ok(filas) = self.listar_de(motor).await {
                    let filas = filas.into_iter().map(|t| (t.infohash.clone(), t));
                    tanda.filas.insert(motor, filas.collect());
                }
            }
        }
        tanda
    }

    /// Las carpetas que se han quedado sin nada se retiran, y las que esperaban su turno ocupan los sitios libres.
    pub(super) async fn acabar_la_tanda(&self, tanda: &Tanda) {
        if !tanda.varias {
            return;
        }
        let movidas =
            std::mem::take(&mut *tanda.movidas.lock().unwrap_or_else(PoisonError::into_inner));
        self.retirar_categorias_vacias(&movidas);
        loop {
            let esperan = self.cola().orden.len();
            self.promover_cola().await;
            // Ya no caben más, o la que tocaba no ha arrancado y ha vuelto a la cola.
            if self.cola().orden.len() >= esperan {
                return;
            }
        }
    }

    /// Retira ahora las carpetas de esas, o cuando se hayan ido todas las de su tanda.
    pub(super) fn retirar_categorias_tras(&self, movidas: &[PathBuf], tanda: &Tanda) {
        if tanda.varias {
            let mut todas = tanda.movidas.lock().unwrap_or_else(PoisonError::into_inner);
            todas.extend_from_slice(movidas);
        } else {
            self.retirar_categorias_vacias(movidas);
        }
    }

    /// Quita unas cuantas de la lista, con sus archivos o sin ellos. `al_irse` oye cada una según acaba, bien o mal;
    /// las que no se han podido siguen en la lista.
    pub async fn quitar_varias(
        &self,
        cuales: Vec<Quitar>,
        mut al_irse: impl FnMut(String, Result<Hecho>) + Send,
    ) {
        let mut tanda = self.tanda(cuales.iter().map(|c| c.id.as_str())).await;
        let se_tiran = cuales.iter().filter(|c| c.a_la_papelera.is_some());
        tanda.se_tiran = se_tiran.map(|c| c.id.clone()).collect();
        let tanda = Arc::new(tanda);
        let mut faltan: HashSet<String> = cuales.iter().map(|c| c.id.clone()).collect();
        let mut van = a_la_vez(cuales, |c| {
            let (yo, tanda) = (self.clone(), Arc::clone(&tanda));
            async move {
                let fin = match &c.a_la_papelera {
                    Some(titulo) => yo.tirar_descarga_en(titulo, &c.id, &tanda).await,
                    None => yo.quitar_en(&c.id, &tanda).await.map(|()| Hecho::default()),
                };
                (c.id, fin)
            }
        });
        while let Some(una) = van.join_next().await {
            match una {
                Ok((id, fin)) => {
                    faltan.remove(&id);
                    al_irse(id, fin);
                }
                Err(e) => undaload_sistema::diario::anotar("quitar", e),
            }
        }
        for id in faltan {
            al_irse(id, Err("se ha cortado a medias: vuelve a quitarla".into()));
        }
        self.acabar_la_tanda(&tanda).await;
    }
}
