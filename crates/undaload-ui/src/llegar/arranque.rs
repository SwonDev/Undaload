//! Qué arranca solo en este Mac y cómo están sus defensas. Se mira y se explica: aquí no se cambia nada.

use std::path::PathBuf;

use undaload_engines::arranque::{self, Arranque, Defensa, Recuerdo};
use undaload_engines::guardado;

use super::iconos::{self, la_app};
use super::{Cuadro, Noticia};
use crate::consultor::ahora;
use crate::runtime::Evento;
use crate::state::{Dialogo, State};

/// Lo que se ha visto.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Visto {
    pub hay: Vec<Arranque>,
    pub defensas: Vec<(Defensa, Option<bool>)>,
    /// Con cuándo se compara lo nuevo, en segundos Unix; cero, es la primera vez.
    pub antes: i64,
}

fn ruta(s: &State) -> Option<PathBuf> {
    s.entorno.junto_a_ajustes("arranque.json")
}

pub fn abrir(s: &mut State) {
    s.llegar.arranque = None;
    s.llegar.arranque_abierto = None;
    s.abrir(Dialogo::Llegar(Cuadro::Arranque));
    let (mac, buzon, ruta) = (s.entorno.mac.clone(), s.entorno.buzon(), ruta(s));
    s.entorno.lanzar(async move {
        let antes: Recuerdo = ruta
            .as_deref()
            .and_then(|r| guardado::leer(r, |b| serde_json::from_slice(b).ok()))
            .unwrap_or_default();
        let hay = match mac.lugares_de_arranque() {
            Some(lugares) => arranque::mirar(&lugares, &antes).await,
            None => Vec::new(),
        };
        let defensas = mac.defensas().await;
        if let Some(ruta) = ruta.filter(|_| !hay.is_empty()) {
            // Lo nuevo es lo que no estaba la última vez que se miró.
            let fin = serde_json::to_vec(&Recuerdo::de(&hay, ahora()))
                .map_err(Into::into)
                .and_then(|datos| guardado::guardar(&ruta, &datos));
            if let Err(e) = fin {
                undaload_sistema::diario::anotar("qué arranca solo", e);
            }
        }
        buzon.enviar(Evento::Llegar(Noticia::Arranque(Visto {
            hay,
            defensas,
            antes: antes.cuando,
        })));
    });
}

pub(super) fn recibir(s: &mut State, visto: Visto) {
    let apps: Vec<PathBuf> = visto
        .hay
        .iter()
        .filter_map(|a| Some(la_app(a.programa.as_deref()?)?.to_owned()))
        .collect();
    s.llegar.arranque = Some(visto);
    iconos::pedir(s, apps);
}

/// Cómo se llama lo que arranca: su app o, si no es de ninguna, su programa. Lo que pone en su ficha es para macOS.
pub fn nombre(a: &Arranque) -> String {
    let programa = a.programa.as_deref();
    programa
        .and_then(la_app)
        .and_then(|app| app.file_stem())
        .or_else(|| programa.and_then(|p| p.file_name()))
        .map_or_else(|| a.nombre.clone(), |n| n.to_string_lossy().into_owned())
}

/// Despliega uno, o lo recoge.
pub fn alternar(s: &mut State, ficha: PathBuf) {
    let abierto = &mut s.llegar.arranque_abierto;
    *abierto = (abierto.as_ref() != Some(&ficha)).then_some(ficha);
}

/// Qué es cada defensa, cómo está y dónde se cambia.
pub fn explicada(d: Defensa, puesta: Option<bool>) -> (&'static str, &'static str) {
    let nombre = match d {
        Defensa::Cifrado => t!("Disco cifrado (FileVault)"),
        Defensa::Cortafuegos => t!("Cortafuegos"),
        Defensa::Actualizaciones => t!("Arreglos de seguridad de macOS"),
    };
    let dicho = match (d, puesta) {
        (_, None) => t!("macOS no lo dice"),
        (Defensa::Cifrado, Some(true)) => t!("Encendido: si te roban el Mac, no se lee"),
        (Defensa::Cifrado, Some(false)) => t!("Apagado: quien tenga el Mac puede leer el disco"),
        (Defensa::Cortafuegos, Some(true)) => {
            t!("Encendido: pregunta antes de dejar entrar conexiones")
        }
        (Defensa::Cortafuegos, Some(false)) => {
            t!("Apagado. En casa, el router ya protege; en redes de otros, conviene")
        }
        (Defensa::Actualizaciones, Some(true)) => t!("Se instalan solos"),
        (Defensa::Actualizaciones, Some(false)) => t!("No se instalan solos: te toca a ti"),
    };
    (nombre, dicho)
}

/// El panel de Ajustes del Sistema en el que se cambia.
pub fn panel(d: Defensa) -> undaload_brain::acciones::Panel {
    use undaload_brain::acciones::Panel;
    match d {
        Defensa::Cifrado => Panel::Privacidad,
        Defensa::Cortafuegos => Panel::Red,
        Defensa::Actualizaciones => Panel::Actualizacion,
    }
}
