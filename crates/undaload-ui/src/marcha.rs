//! Qué tiene Undaload entre manos y, según eso, qué pasa al cerrar la ventana o al pulsar ⌘Q.
//!
//! Lo preguntan el cierre, la salida, el icono de la barra de menús y su panel. Aquí no se cierra ni se
//! enseña nada: solo se decide.

use serde::{Deserialize, Serialize};
use undaload_engines::{EngineKind, EstadoDescarga, salud};

use crate::descarga::{self, Situacion};
use crate::state::{Fila, State, Verificacion};
use crate::{encargo, musica};

/// Lo que hay en marcha ahora mismo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marcha {
    /// Bajan, esperan su turno o se están añadiendo.
    pub bajan: usize,
    /// Otros las pueden recibir.
    pub se_comparten: usize,
    /// Se revisa lo que ya hay de ellas en el disco.
    pub se_comprueban: usize,
    /// Se buscan virus en ellas.
    pub se_analizan: usize,
    /// Se descomprime, se muda de carpeta o se instala algo: cortarlo lo dejaría a medias.
    pub trabaja: bool,
    /// El asistente contesta o tiene encargos a medias.
    pub asistente: bool,
    /// Suena música o un audiolibro.
    pub musica: bool,
    /// Algo se ve en la tele.
    pub tele: bool,
    /// Un vídeo sigue en su ventana pequeña.
    pub video: bool,
}

impl Marcha {
    pub fn de(s: &State) -> Self {
        Self::con(s, &s.filas_hechas())
    }

    /// Como [`Self::de`], para quien ya tiene las filas.
    pub fn con(s: &State, filas: &[Fila]) -> Self {
        // Las que su motor acaba de aceptar no salen en la lista hasta la vuelta siguiente.
        let en_camino = s
            .recien_pedidas
            .iter()
            .filter(|id| !filas.iter().any(|f| f.id == **id))
            .count();
        let mut m = Self {
            bajan: s.altas.values().filter(|a| a.fallo.is_none()).count() + en_camino,
            trabaja: s.entorno.trabajando() || !s.cambiando.is_empty(),
            se_analizan: s
                .verificaciones
                .values()
                .filter(|v| matches!(v, Verificacion::Analizando))
                .count(),
            asistente: s.pensando
                || !s.esperando.is_empty()
                || s.encargos
                    .iter()
                    .any(|e| e.estado == encargo::Estado::EnMarcha),
            musica: musica::sonando(s),
            tele: s.viendo.as_ref().is_some_and(|v| v.en_la_tele()),
            video: s.flotante.is_some() || s.aparte.is_some(),
            ..Self::default()
        };
        for f in filas {
            match descarga::situacion(s, f) {
                Situacion::Bajando | Situacion::EnCola(_) => m.bajan += 1,
                // Sin red o sin su motor todavía: en cuanto pueda, sigue sola.
                Situacion::Parada(motivo) if salud::sigue_sola(&motivo) => m.bajan += 1,
                Situacion::SinMotor(None) if quiere_bajar(f) => m.bajan += 1,
                Situacion::Comprobando => m.se_comprueban += 1,
                Situacion::Suya { se_comparte: true } => m.se_comparten += 1,
                Situacion::Terminada if se_ofrece(f) => m.se_comparten += 1,
                _ => {}
            }
        }
        m
    }

    /// ¿Hay algo que se cortaría al salir?
    pub fn hay(self) -> bool {
        self != Self::default()
    }

    /// ¿Queda algo que tenga final? Compartir no lo tiene, y lo que se ve o se oye lo para la persona.
    pub fn por_acabar(self) -> bool {
        self.bajan + self.se_comprueban + self.se_analizan > 0 || self.trabaja || self.asistente
    }

    /// Lo que se pregunta antes de salir del todo; lo primero, lo que más duele cortar.
    pub fn pregunta(self) -> String {
        let cuantas = |n: usize, una: &str, varias: &str| match n {
            1 => una.to_owned(),
            n => varias.replace("{}", &n.to_string()),
        };
        if self.bajan > 0 {
            cuantas(
                self.bajan,
                t!("Queda 1 descarga. ¿La dejo acabar?"),
                t!("Quedan {} descargas. ¿Las dejo acabar?"),
            )
        } else if self.se_comprueban > 0 {
            cuantas(
                self.se_comprueban,
                t!("Se está comprobando 1 descarga. ¿La dejo acabar?"),
                t!("Se están comprobando {} descargas. ¿Las dejo acabar?"),
            )
        } else if self.se_analizan > 0 {
            cuantas(
                self.se_analizan,
                t!("Se está analizando 1 descarga. ¿La dejo acabar?"),
                t!("Se están analizando {} descargas. ¿Las dejo acabar?"),
            )
        } else if self.trabaja {
            t!("Hay un trabajo a medias. ¿Lo dejo acabar?").to_owned()
        } else if self.asistente {
            t!("Undine está trabajando. ¿La dejo acabar?").to_owned()
        } else if self.tele {
            t!("Estás viendo algo en la tele. ¿Sigo?").to_owned()
        } else if self.video {
            t!("Hay un vídeo abierto. ¿Sigo?").to_owned()
        } else if self.musica {
            t!("Está sonando algo. ¿Sigo?").to_owned()
        } else if self.se_comparten == 0 {
            t!("Ya ha acabado todo. ¿Salgo?").to_owned()
        } else {
            cuantas(
                self.se_comparten,
                t!("Compartes 1 descarga. ¿Sigo?"),
                t!("Compartes {} descargas. ¿Sigo?"),
            )
        }
    }
}

/// Una terminada que su motor sigue ofreciendo a otros. Las de una web no se comparten.
fn se_ofrece(f: &Fila) -> bool {
    f.viva
        && f.estado == EstadoDescarga::Completada
        && matches!(f.motor, EngineKind::Rqbit | EngineKind::Amule)
}

fn quiere_bajar(f: &Fila) -> bool {
    matches!(
        f.estado,
        EstadoDescarga::Descargando | EstadoDescarga::EnCola
    )
}

/// Lo que elige la persona para cuando cierra la ventana sin nada en marcha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SinNada {
    /// Undaload se queda en la barra de menús.
    #[default]
    Quedarse,
    /// Se cierra del todo.
    Salir,
}

impl SinNada {
    pub const TODOS: [Self; 2] = [Self::Quedarse, Self::Salir];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Quedarse => t!("Seguir en la barra"),
            Self::Salir => t!("Salir del todo"),
        }
    }
}

/// Lo que elige para ⌘Q con algo en marcha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConAlgo {
    #[default]
    Preguntar,
    /// Sigue en la barra de menús sin preguntar.
    Quedarse,
    /// Se cierra del todo sin preguntar.
    Salir,
}

impl ConAlgo {
    pub const TODOS: [Self; 3] = [Self::Preguntar, Self::Quedarse, Self::Salir];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Preguntar => t!("Preguntar"),
            Self::Quedarse => t!("Seguir en la barra"),
            Self::Salir => t!("Salir del todo"),
        }
    }
}

/// Lo que se hace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fin {
    /// Se cierra la ventana y todo sigue en la barra de menús.
    ALaBarra,
    /// Se pregunta, con la app como estaba.
    Preguntar,
    /// Se guarda y se sale.
    Salir,
}

/// La persona cierra la ventana: con el botón rojo, ⌘W o el menú.
pub fn al_cerrar_la_ventana(m: Marcha, elegido: SinNada) -> Fin {
    if m.hay() || elegido == SinNada::Quedarse {
        Fin::ALaBarra
    } else {
        Fin::Salir
    }
}

/// Alguien pide salir. Solo se puede preguntar si es la persona: apagar el Mac o ponerse al día no esperan.
/// `preguntado` es que la pregunta ya está delante: pedirlo otra vez es contestar que sí.
pub fn al_pedir_salir(m: Marcha, elegido: ConAlgo, la_persona: bool, preguntado: bool) -> Fin {
    if !la_persona || preguntado || !m.hay() {
        return Fin::Salir;
    }
    match elegido {
        ConAlgo::Preguntar => Fin::Preguntar,
        ConAlgo::Quedarse => Fin::ALaBarra,
        ConAlgo::Salir => Fin::Salir,
    }
}

#[cfg(test)]
mod tests;
