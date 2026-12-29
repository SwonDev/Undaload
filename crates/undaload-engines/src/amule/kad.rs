//! Las búsquedas de Kad en marcha. Kad guarda cada una bajo su primera palabra y no admite dos con la misma
//! hasta que la anterior acaba, unos 45 segundos. Por eso la misma pregunta se comparte en vez de repetirla, y
//! otra que solo comparte palabra se hace por otra de las suyas o espera su turno.

use std::collections::HashMap;
use std::sync::{Arc, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use super::{AmlueapiClient, Donde, ESPERA_KAD, OTRA_IGUAL, Visto};
use crate::Result;
use crate::ed2k::Tipo;

/// Lo que se dice cuando la palabra no se ha soltado a tiempo.
pub(super) const OCUPADA: &str = "Kad sigue con otra búsqueda que empieza igual";
/// Lo que tarda en soltarse una palabra, con lo que Kad se toma para cerrarla.
const ESPERA_PALABRA: Duration = Duration::from_secs(ESPERA_KAD.as_secs() + 14);

/// Una forma de hacer la misma pregunta: la palabra por la que se guarda, y el texto que la pone delante.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Forma {
    pub(crate) palabra: String,
    pub(crate) texto: String,
}

/// Lo que se sabe de una búsqueda en marcha.
#[derive(Clone, Default)]
struct Va {
    vistos: Arc<Vec<Visto>>,
    /// Sube con cada mirada, aunque no haya nada nuevo.
    vez: u64,
    fin: Option<Fin>,
}

#[derive(Clone)]
enum Fin {
    Cuantos(usize),
    /// Kad aún no había soltado la palabra.
    Ocupada,
    Fallo(String),
}

/// La tarea que busca. Vive mientras alguien espera lo que dé.
struct Tarea(tokio::task::AbortHandle);

impl Drop for Tarea {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct EnMarcha {
    forma: Forma,
    tipo: Option<Tipo>,
    va: watch::Receiver<Va>,
    tarea: Weak<Tarea>,
}

#[derive(Default)]
pub(super) struct Registro {
    en_marcha: Vec<EnMarcha>,
    /// Las que Kad ha rechazado, y cuándo: las tiene una búsqueda que ya no es de nadie de aquí.
    rechazadas: HashMap<String, Instant>,
}

/// Lo que toca hacer con una pregunta.
struct Sigo {
    forma: Forma,
    va: watch::Receiver<Va>,
    _tarea: Arc<Tarea>,
}

impl AmlueapiClient {
    /// Busca en Kad de la primera de esas `formas` cuya palabra esté libre. Si alguna es una búsqueda que ya está
    /// en marcha, se engancha a ella; si están todas ocupadas, espera. Entrega lo que hay a cada mirada y
    /// devuelve cuántos archivos distintos ha dado.
    ///
    /// # Errors
    /// Si aMule no la acepta, o ninguna palabra queda libre a tiempo.
    pub(crate) async fn buscar_en_kad(
        &self,
        formas: &[Forma],
        tipo: Option<Tipo>,
        mut llega: impl FnMut(Vec<Visto>),
    ) -> Result<usize> {
        let limite = Instant::now() + ESPERA_PALABRA;
        loop {
            let Some(mut sigo) = self.engancharse(formas, tipo) else {
                if Instant::now() >= limite {
                    return Err(OCUPADA.into());
                }
                tokio::time::sleep(OTRA_IGUAL).await;
                continue;
            };
            let mut vez = 0;
            let fin = loop {
                let va = sigo.va.borrow_and_update().clone();
                if va.vez > vez {
                    vez = va.vez;
                    llega(va.vistos.as_ref().clone());
                }
                if let Some(fin) = va.fin {
                    break fin;
                }
                let Ok(()) = sigo.va.changed().await else {
                    break Fin::Fallo("La búsqueda se ha cortado".to_owned());
                };
            };
            match fin {
                Fin::Cuantos(n) => return Ok(n),
                Fin::Fallo(motivo) => return Err(motivo.into()),
                Fin::Ocupada => {
                    let palabra = sigo.forma.palabra.clone();
                    self.kad().rechazadas.insert(palabra, Instant::now());
                }
            }
        }
    }

    fn kad(&self) -> MutexGuard<'_, Registro> {
        self.kad.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// La que ya hace esa misma pregunta, o una nueva por la primera palabra libre. Nada si no hay ninguna.
    fn engancharse(&self, formas: &[Forma], tipo: Option<Tipo>) -> Option<Sigo> {
        let mut kad = self.kad();
        kad.en_marcha
            .retain(|e| e.va.borrow().fin.is_none() && e.tarea.strong_count() > 0);
        kad.rechazadas
            .retain(|_, cuando| cuando.elapsed() < OTRA_IGUAL);
        let igual = kad
            .en_marcha
            .iter()
            .filter(|e| e.tipo == tipo && formas.iter().any(|f| f.texto == e.forma.texto))
            .find_map(|e| {
                Some(Sigo {
                    forma: e.forma.clone(),
                    va: e.va.clone(),
                    _tarea: e.tarea.upgrade()?,
                })
            });
        if igual.is_some() {
            return igual;
        }
        let forma = formas
            .iter()
            .find(|f| {
                let suya = |e: &EnMarcha| e.forma.palabra == f.palabra;
                !kad.en_marcha.iter().any(suya) && !kad.rechazadas.contains_key(&f.palabra)
            })?
            .clone();
        let (dice, va) = watch::channel(Va::default());
        let (cliente, texto) = (self.clone(), forma.texto.clone());
        let tarea = tokio::spawn(async move {
            let fin = cliente
                .buscar_en(Donde::Kad, &texto, tipo, |vistos| {
                    dice.send_modify(|va| {
                        va.vistos = Arc::new(vistos);
                        va.vez += 1;
                    });
                })
                .await;
            let fin = match fin {
                Ok(n) => Fin::Cuantos(n),
                Err(e) => match crate::fallos::frase(e.as_ref()) {
                    motivo if motivo == OCUPADA => Fin::Ocupada,
                    motivo => Fin::Fallo(motivo),
                },
            };
            dice.send_modify(|va| va.fin = Some(fin));
        });
        let tarea = Arc::new(Tarea(tarea.abort_handle()));
        kad.en_marcha.push(EnMarcha {
            forma: forma.clone(),
            tipo,
            va: va.clone(),
            tarea: Arc::downgrade(&tarea),
        });
        Some(Sigo {
            forma,
            va,
            _tarea: tarea,
        })
    }
}

/// ¿Es que Kad tiene todavía otra búsqueda con esa palabra? Es lo esperado, no un fallo. aMule lo dice en el
/// idioma del Mac.
pub(super) fn es_ocupada(motivo: &str) -> bool {
    motivo.starts_with("[amuled_rejected]")
        && ["ya está", "already on search list"]
            .iter()
            .any(|dice| motivo.contains(dice))
}

#[cfg(test)]
mod tests;
