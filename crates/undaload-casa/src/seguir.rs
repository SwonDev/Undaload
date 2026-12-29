//! Contarse por dónde va cada cosa, solo entre los Mac que la persona ha dicho que son suyos.
//!
//! Cada uno pregunta diciendo hasta dónde sabe del otro, y en la misma vuelta va lo suyo y viene lo del otro. Nadie
//! apunta lo que cree haber entregado: lo dice quien lo ha guardado, cada vez. Si se corta a mitad, la siguiente empieza
//! donde se quedó.
//!
//! A quien no sea de la persona se le contesta como a cualquier dirección que no existe: ni sabe que esto está.

use std::sync::Arc;
use std::time::Duration;

use hyper::body::Incoming;
use hyper::{Request, StatusCode};
use serde::{Deserialize, Serialize};
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::mios::{Ficha, POR_ENVIO};
use undaload_engines::store::Store;

use crate::cliente::{Linea, Sitio};
use crate::escucha::{Respuesta, estado, json, leer_json};
use crate::vecindad::{Vecindad, Yo};
use crate::{Fallo, Huella};

pub(crate) const CAMINO: &str = "/api/undaload/v1/seguir";
/// Un envío entero con los textos más largos que se admiten no pasa de esto.
const TOPE: usize = 8 * 1024 * 1024;
/// Vueltas de una conversación: con ellas pasa más de lo que se guarda de cada uno.
const VUELTAS: usize = 100;
/// Lo que se junta antes de contarlo, para no llamar dos veces por lo mismo.
const JUNTAR: Duration = Duration::from_millis(300);

/// Lo que va en cada vuelta, en las dos direcciones.
#[derive(Debug, Serialize, Deserialize)]
struct Vuelta {
    /// Hasta dónde tiene guardado de quien lo lee.
    tengo: u64,
    fichas: Vec<Ficha>,
}

/// La base, fuera del hilo que atiende la red.
async fn en_la_base<T: Send + 'static>(
    base: &Store,
    que: impl FnOnce(&Store) -> undaload_engines::Result<T> + Send + 'static,
) -> Option<T> {
    let base = base.clone();
    let hecho = tokio::task::spawn_blocking(move || que(&base)).await.ok()?;
    match hecho {
        Ok(hecho) => Some(hecho),
        Err(e) => {
            Err::<(), _>(e).ha_fallado("casa");
            None
        }
    }
}

/// Otro Mac cuenta lo suyo y pregunta por lo de aquí.
pub(crate) async fn atender(
    yo: &Arc<Yo>,
    peticion: Request<Incoming>,
    huella: Huella,
) -> Respuesta {
    let Some(base) = yo.base().filter(|_| yo.es_mio(&huella)) else {
        return estado(StatusCode::NOT_FOUND);
    };
    let suya: Vuelta = match leer_json(peticion.into_body(), TOPE).await {
        Ok(suya) => suya,
        Err(r) => return r,
    };
    let llegan = !suya.fichas.is_empty();
    let hecha = en_la_base(&base, move |base| {
        // Primero se guarda: lo que se le diga que se tiene, ya se tiene.
        let tengo = base.llega_de(&huella.to_string(), &suya.fichas)?;
        let fichas = base.para_los_mios(suya.tengo)?;
        Ok(Vuelta { tengo, fichas })
    });
    // Mientras se guardaba ha podido dejar de ser suyo.
    match hecha.await.filter(|_| yo.es_mio(&huella)) {
        Some(mia) => {
            if llegan {
                yo.han_contado();
            }
            json(&mia)
        }
        None => {
            yo.soltar_si_no_es_mio(&huella);
            estado(StatusCode::NOT_FOUND)
        }
    }
}

impl Yo {
    /// Lo ha dicho la persona, y se compararon los números al emparejarlos.
    pub(crate) fn es_mio(&self, quien: &Huella) -> bool {
        let d = self.dentro();
        d.conocidos
            .get(quien)
            .is_some_and(|c| c.mio && c.comprobado)
    }

    pub(crate) fn base(&self) -> Option<Store> {
        self.suyo.as_ref().map(|s| s.base.clone())
    }

    fn han_contado(&self) {
        if let Some(suyo) = &self.suyo {
            (suyo.ha_cambiado)();
        }
    }

    /// Borra lo que llegó de uno que ya no lo es.
    pub(crate) fn soltar_si_no_es_mio(&self, quien: &Huella) {
        if let Some(base) = self.base().filter(|_| !self.es_mio(quien)) {
            let _ = base.ya_no_es_mio(&quien.to_string()).ha_fallado("casa");
            self.dejar_las_de(&base, quien);
            self.han_contado();
        }
    }

    /// Los que son suyos y dónde están, también los que no han dicho nada todavía desde que se abrió la app.
    pub(crate) fn los_mios(&self) -> Vec<(Huella, Sitio)> {
        let suyos: Vec<(Huella, Option<Sitio>)> = {
            let d = self.dentro();
            let suyos = d.conocidos.iter().filter(|(_, c)| c.mio && c.comprobado);
            suyos
                .map(|(h, c)| {
                    let de_antes = c.donde.and_then(|(ip, puerto)| {
                        let red = d.redes.iter().find(|r| r.contiene(ip))?.clone();
                        Some(Sitio { red, ip, puerto })
                    });
                    (*h, de_antes)
                })
                .collect()
        };
        suyos
            .into_iter()
            .filter_map(|(h, de_antes)| Some((h, self.sitio_de(&h).map(|(_, s)| s).or(de_antes)?)))
            .collect()
    }

    /// Cada vez que hay algo que contar, o aparece uno de los suyos, se habla con los que estén.
    pub(crate) async fn contar_a_los_mios(self: Arc<Self>) {
        loop {
            self.por_contar.notified().await;
            tokio::time::sleep(JUNTAR).await;
            let llamadas = self.los_mios().into_iter().map(|(quien, sitio)| {
                let yo = self.clone();
                async move {
                    // Si no está, lo pendiente sigue pendiente: lo dirá él cuando vuelva.
                    let _ = yo.hablar_con(&quien, &sitio).await;
                }
            });
            futures_util::future::join_all(llamadas).await;
        }
    }

    /// Una conversación entera: acaba cuando ninguno tiene nada más que contar.
    async fn hablar_con(&self, quien: &Huella, sitio: &Sitio) -> Result<(), Fallo> {
        let Some(base) = self.base() else {
            return Ok(());
        };
        let de_dentro = || Fallo::Otro("la base no contesta".to_owned());
        let suyo = quien.to_string();
        let mut linea = Linea::abrir(&self.identidad, sitio, Some(*quien)).await?;
        let de = suyo.clone();
        let mut tengo = en_la_base(&base, move |b| b.tengo_de(&de))
            .await
            .ok_or_else(de_dentro)?;
        // La primera va vacía: hasta que contesta no se sabe qué le falta, ni si aquí se es de los suyos.
        let mut fichas = Vec::new();
        for _ in 0..VUELTAS {
            let va = Vuelta { tengo, fichas };
            let (dice, cuerpo) = linea.decir(CAMINO, &va).await?;
            if dice == StatusCode::NOT_FOUND {
                // Allí ya no se es de los suyos, o no lo han dicho todavía. Lo que hubiera de él se borra también aquí.
                en_la_base(&base, move |b| b.ya_no_es_mio(&suyo)).await;
                self.han_contado();
                return Err(Fallo::Rechazado);
            }
            if dice != StatusCode::OK {
                return Err(Fallo::NoContesta);
            }
            let suya: Vuelta = serde_json::from_slice(&cuerpo).map_err(|_| Fallo::NoContesta)?;
            if !self.es_mio(quien) {
                return Ok(());
            }
            let (de, llegan) = (suyo.clone(), suya.fichas.len());
            let (guardado, faltan) = en_la_base(&base, move |b| {
                Ok((b.llega_de(&de, &suya.fichas)?, b.para_los_mios(suya.tengo)?))
            })
            .await
            .ok_or_else(de_dentro)?;
            if llegan > 0 {
                self.han_contado();
            }
            self.soltar_si_no_es_mio(quien);
            if faltan.is_empty() && llegan < POR_ENVIO {
                return Ok(());
            }
            (tengo, fichas) = (guardado, faltan);
        }
        Ok(())
    }
}

impl Vecindad {
    /// Ese aparato es de la persona, o ya no. Solo vale con uno con el que se compararon los números; dice si vale. Al
    /// dejar de serlo se borra lo que llegó de él, y él borra lo de aquí en cuanto se hablen.
    #[must_use]
    pub fn es_mio(&self, quien: &Huella, si: bool) -> bool {
        {
            let mut d = self.0.dentro();
            let Some(c) = d.conocidos.get_mut(quien).filter(|c| c.comprobado) else {
                return false;
            };
            c.mio = si;
        }
        self.0.guardar_conocidos();
        self.0.soltar_si_no_es_mio(quien);
        self.0.por_contar.notify_one();
        self.0.avisar_a_las_iguales();
        true
    }

    /// Hay algo nuevo que contar a los suyos.
    pub fn hay_que_contar(&self) {
        self.0.por_contar.notify_one();
    }
}
