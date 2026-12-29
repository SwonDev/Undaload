//! Lo que frena a cada descarga, medido. Aquí solo hay hechos: qué límite tiene ella sola, si va al paso del disco y si
//! ha llegado alguien de fuera. Qué se dice con ellos lo decide la interfaz.

use std::collections::HashMap;
use std::num::NonZeroU32;

use super::EngineManager;
use crate::engine::EngineKind;

/// Lo que tiene que llevar en marcha para que no haber recibido a nadie diga algo.
const RATO_SIN_NADIE: u64 = 10 * 60;

/// Lo que se sabe de una.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Freno {
    /// Lo que se le ha puesto a ella sola, en bytes por segundo.
    pub limite: Option<NonZeroU32>,
    /// Llega más deprisa de lo que se escribe. Solo se mide en lo que baja de una web.
    pub disco: bool,
}

/// Lo de todas.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frenos {
    /// Las que tienen algo.
    pub de: HashMap<String, Freno>,
    /// Los torrents llevan un buen rato escuchando por esta red y no ha llegado nadie de fuera. Si en ese rato no había
    /// ninguno en marcha no quiere decir nada: eso lo sabe quien pregunta.
    pub nadie_llega: bool,
}

impl EngineManager {
    /// Lo que frena a las que se dan. Puede leer del disco: no es para el hilo de la interfaz.
    #[must_use]
    pub fn frenos<'a>(&self, bajan: impl Iterator<Item = (EngineKind, &'a str)>) -> Frenos {
        let directas = self.directas_instancia();
        let de = bajan
            .filter_map(|(motor, id)| {
                let suyo = Freno {
                    limite: self.limites_puestos(motor, id).bajada,
                    disco: motor == EngineKind::Directa
                        && directas.as_ref().is_some_and(|d| d.frena_el_disco(id)),
                };
                (suyo != Freno::default()).then(|| (id.to_owned(), suyo))
            })
            .collect();
        let nadie_llega = self.rqbit_actual().is_some_and(|motor| {
            let cuentas = motor.session().stats_snapshot();
            motor.puerto_escucha().is_some()
                && cuentas.uptime_seconds >= RATO_SIN_NADIE
                && cuentas.counters.incoming == 0
        });
        Frenos { de, nadie_llega }
    }
}
